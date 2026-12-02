//! System Link for devices without raw Ethernet access (iPhone).
//!
//! System Link is raw UDP-3074 Ethernet frames from IP 0.0.0.1, which needs
//! Npcap on Windows and cannot be sent from iOS at all. A PC running the
//! bridge (`xbox_bridge` in the game, or the `xbox_bridge` binary) forwards
//! those frames between its network adapter and one remote client over plain
//! UDP, and gives that client what the PC already has from its own
//! `xbox-link.cfg`: the broadcast keys, the adapter's MAC and IPv4, the
//! SendTables and each map's string table dictionary.
//!
//! The remote client builds its frames with the PC's MAC, so to the Xbox it
//! is the PC: one player per bridge, and not the PC itself at the same time.
//!
//! Wire (UDP on [`PORT`]; TCP on any free port, given in the reply: other
//! tools, such as AltServer, hold ports around it):
//! - client -> bridge UDP `MAGIC 'H'`: hello / keepalive (every 2 s).
//! - bridge -> client UDP `MAGIC 'I'` mac(6) ip(4) auth(16) cipher(24)
//!   iv_seed(8) tcp_port(u16 LE): the reply to every hello.
//! - any other datagram either way is one Ethernet frame.
//! - TCP: one request line, `SENDTABLES` or `DICT <map>`; the answer is a
//!   u32 LE length and the bytes (a dictionary is its strings NUL-separated;
//!   length 0 when there is none).

use crate::xnet::Keys;
use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4, TcpStream, UdpSocket};
use std::time::{Duration, Instant};

pub const PORT: u16 = 27091;
const MAGIC: &[u8; 8] = b"L4D2RXB1";
const INFO_LEN: usize = 8 + 1 + 6 + 4 + 16 + 24 + 8 + 2;

/// What a client needs from the bridge's PC.
#[derive(Clone, Debug)]
pub struct Info {
    pub mac: [u8; 6],
    pub ip: [u8; 4],
    pub keys: Keys,
    /// Where the bridge serves SendTables and dictionaries.
    pub tcp_port: u16,
}

#[cfg_attr(not(any(windows, test)), allow(dead_code))]
fn encode_info(info: &Info) -> Vec<u8> {
    let mut out = MAGIC.to_vec();
    out.push(b'I');
    out.extend_from_slice(&info.mac);
    out.extend_from_slice(&info.ip);
    out.extend_from_slice(&info.keys.auth);
    out.extend_from_slice(&info.keys.cipher);
    out.extend_from_slice(&info.keys.iv_seed);
    out.extend_from_slice(&info.tcp_port.to_le_bytes());
    out
}

fn decode_info(b: &[u8]) -> Option<Info> {
    if b.len() != INFO_LEN || &b[..8] != MAGIC || b[8] != b'I' {
        return None;
    }
    let b = &b[9..];
    Some(Info {
        mac: b[0..6].try_into().ok()?,
        ip: b[6..10].try_into().ok()?,
        keys: Keys { auth: b[10..26].try_into().ok()?, cipher: b[26..50].try_into().ok()?, iv_seed: b[50..58].try_into().ok()? },
        tcp_port: u16::from_le_bytes([b[58], b[59]]),
    })
}

fn hello() -> Vec<u8> {
    let mut out = MAGIC.to_vec();
    out.push(b'H');
    out
}

/// The client end of a bridge: Ethernet frames over UDP.
pub struct Tunnel {
    socket: UdpSocket,
    pub peer: SocketAddr,
    pub info: Info,
    last_hello: Instant,
    last_heard: Instant,
}

impl Tunnel {
    /// Find a bridge: say hello to each candidate address until one answers.
    /// `stop` is polled between rounds; returns Ok(None) when it says stop.
    pub fn find(candidates: &[Ipv4Addr], mut stop: impl FnMut() -> bool) -> Result<Option<Tunnel>, String> {
        let socket = UdpSocket::bind("0.0.0.0:0").map_err(|e| e.to_string())?;
        socket.set_read_timeout(Some(Duration::from_millis(5))).map_err(|e| e.to_string())?;
        let mut buf = [0u8; 2048];
        for round_no in 0u32.. {
            for ip in candidates {
                let _ = socket.send_to(&hello(), SocketAddrV4::new(*ip, PORT));
            }
            // Quickly at first, then every 3 s while nobody answers.
            let wait = Duration::from_millis(if round_no < 5 { 1000 } else { 3000 });
            let round = Instant::now();
            while round.elapsed() < wait {
                if let Ok((n, from)) = socket.recv_from(&mut buf) {
                    if let Some(info) = decode_info(&buf[..n]) {
                        return Ok(Some(Tunnel { socket, peer: from, info, last_hello: Instant::now(), last_heard: Instant::now() }));
                    }
                }
            }
            if stop() {
                return Ok(None);
            }
        }
        Ok(None)
    }

    fn keepalive(&mut self) {
        if self.last_hello.elapsed() > Duration::from_secs(2) {
            self.last_hello = Instant::now();
            let _ = self.socket.send_to(&hello(), self.peer);
        }
    }

    pub fn send(&mut self, frame: &[u8]) -> Result<(), String> {
        self.keepalive();
        self.socket.send_to(frame, self.peer).map(|_| ()).map_err(|e| e.to_string())
    }

    /// Next frame from the bridge, or None after a short wait.
    pub fn recv(&mut self) -> Result<Option<Vec<u8>>, String> {
        self.keepalive();
        let mut buf = [0u8; 2048];
        match self.socket.recv_from(&mut buf) {
            Ok((n, from)) if from == self.peer => {
                self.last_heard = Instant::now();
                if buf[..n].starts_with(MAGIC) {
                    return Ok(None);
                }
                Ok(Some(buf[..n].to_vec()))
            }
            Ok(_) => Ok(None),
            Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {
                if self.last_heard.elapsed() > Duration::from_secs(10) {
                    return Err("lost the PC bridge (no answer for 10 s)".into());
                }
                Ok(None)
            }
            Err(e) => Err(e.to_string()),
        }
    }

    fn request(&self, line: &str) -> Result<Vec<u8>, String> {
        let mut s = TcpStream::connect_timeout(&SocketAddr::new(self.peer.ip(), self.info.tcp_port), Duration::from_secs(3))
            .map_err(|e| format!("bridge {}: {e}", self.peer.ip()))?;
        s.set_read_timeout(Some(Duration::from_secs(10))).map_err(|e| e.to_string())?;
        s.write_all(format!("{line}\n").as_bytes()).map_err(|e| e.to_string())?;
        let mut len = [0u8; 4];
        s.read_exact(&mut len).map_err(|e| e.to_string())?;
        let mut out = vec![0u8; u32::from_le_bytes(len) as usize];
        s.read_exact(&mut out).map_err(|e| e.to_string())?;
        Ok(out)
    }

    pub fn sendtables(&self) -> Result<String, String> {
        let b = self.request("SENDTABLES")?;
        if b.is_empty() {
            return Err("the PC bridge has no sendtables".into());
        }
        String::from_utf8(b).map_err(|e| e.to_string())
    }

    pub fn dictionary(&self, map: &str) -> Option<Vec<String>> {
        let b = self.request(&format!("DICT {map}")).ok()?;
        if b.is_empty() {
            return None;
        }
        Some(b.split(|&c| c == 0).map(|s| String::from_utf8_lossy(s).into_owned()).collect())
    }
}

/// Raw Ethernet I/O: Npcap on this PC, or a bridge on another one.
pub enum Frames {
    #[cfg(windows)]
    Pcap(crate::sys::Pcap),
    Tunnel(Tunnel),
}

impl Frames {
    pub fn send(&mut self, frame: &[u8]) -> Result<(), String> {
        match self {
            #[cfg(windows)]
            Frames::Pcap(p) => p.send(frame),
            Frames::Tunnel(t) => t.send(frame),
        }
    }
    pub fn recv(&mut self) -> Result<Option<Vec<u8>>, String> {
        match self {
            #[cfg(windows)]
            Frames::Pcap(p) => p.recv(),
            Frames::Tunnel(t) => t.recv(),
        }
    }
}

/// The PC end. Windows + Npcap only.
#[cfg(windows)]
pub mod server {
    use super::*;
    use crate::sys::Pcap;
    use std::net::TcpListener;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};

    #[derive(Clone, Debug)]
    pub struct BridgeConfig {
        pub keys: Keys,
        pub local_address: String,
        pub sendtables: PathBuf,
        pub maps: PathBuf,
    }

    /// A running bridge; dropping it stops it.
    pub struct Bridge {
        stop: Arc<AtomicBool>,
        pub messages: Arc<Mutex<Vec<String>>>,
    }

    impl Drop for Bridge {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::Relaxed);
        }
    }

    fn say(messages: &Arc<Mutex<Vec<String>>>, text: String) {
        println!("Xbox bridge: {text}");
        let mut m = messages.lock().unwrap();
        m.push(text);
        if m.len() > 100 {
            m.remove(0);
        }
    }

    pub fn start(cfg: BridgeConfig) -> Result<Bridge, String> {
        let (device, mac) = crate::client::adapter(&cfg.local_address)?;
        let ip: Vec<u8> = cfg.local_address.split('.').filter_map(|p| p.parse().ok()).collect();
        let ip: [u8; 4] = ip.try_into().map_err(|_| format!("bad local_address {}", cfg.local_address))?;
        let mut pcap = Pcap::open(&device, 2)?;
        let udp = UdpSocket::bind(("0.0.0.0", PORT)).map_err(|e| format!("UDP {PORT}: {e}"))?;
        udp.set_nonblocking(true).map_err(|e| e.to_string())?;
        let tcp = TcpListener::bind(("0.0.0.0", 0)).map_err(|e| format!("TCP: {e}"))?;
        tcp.set_nonblocking(true).map_err(|e| e.to_string())?;
        let tcp_port = tcp.local_addr().map_err(|e| e.to_string())?.port();
        let info = Info { mac, ip, keys: cfg.keys.clone(), tcp_port };
        let stop = Arc::new(AtomicBool::new(false));
        let messages = Arc::new(Mutex::new(Vec::new()));
        let (stop2, msgs) = (stop.clone(), messages.clone());
        say(&messages, format!("listening on {}:{PORT} for a phone", cfg.local_address));
        std::thread::Builder::new()
            .name("xbox-bridge".into())
            .spawn(move || {
                let mut peer: Option<(SocketAddr, Instant)> = None;
                let mut buf = [0u8; 2048];
                let (mut up, mut down) = (0u64, 0u64);
                let mut report = Instant::now();
                while !stop2.load(Ordering::Relaxed) {
                    // Files over TCP.
                    while let Ok((mut s, from)) = tcp.accept() {
                        let _ = s.set_nonblocking(false);
                        let _ = s.set_read_timeout(Some(Duration::from_secs(3)));
                        let mut line = Vec::new();
                        let mut b = [0u8; 1];
                        while let Ok(1) = s.read(&mut b) {
                            if b[0] == b'\n' || line.len() > 200 {
                                break;
                            }
                            line.push(b[0]);
                        }
                        let line = String::from_utf8_lossy(&line).trim().to_string();
                        let body: Vec<u8> = if line == "SENDTABLES" {
                            std::fs::read(&cfg.sendtables).unwrap_or_default()
                        } else if let Some(map) = line.strip_prefix("DICT ") {
                            let map: String = map.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
                            std::fs::read(cfg.maps.join(format!("{map}.360.bsp")))
                                .ok()
                                .and_then(|b| crate::entities::dictionary_from_bsp(&b))
                                .map(|d| d.join("\0").into_bytes())
                                .unwrap_or_default()
                        } else {
                            Vec::new()
                        };
                        say(&msgs, format!("{from}: {line} ({} bytes)", body.len()));
                        let _ = s.write_all(&(body.len() as u32).to_le_bytes());
                        let _ = s.write_all(&body);
                    }
                    // Phone -> Xbox.
                    while let Ok((n, from)) = udp.recv_from(&mut buf) {
                        if buf[..n].starts_with(MAGIC) {
                            if peer.is_none_or(|(p, _)| p != from) {
                                say(&msgs, format!("phone connected from {from}"));
                            }
                            peer = Some((from, Instant::now()));
                            let _ = udp.send_to(&encode_info(&info), from);
                        } else if peer.is_some_and(|(p, _)| p == from) {
                            up += 1;
                            if let Err(e) = pcap.send(&buf[..n]) {
                                say(&msgs, format!("send failed: {e}"));
                            }
                        }
                    }
                    if peer.is_some_and(|(_, at)| at.elapsed() > Duration::from_secs(15)) {
                        say(&msgs, "phone gone (no keepalive for 15 s)".into());
                        peer = None;
                    }
                    // Xbox -> phone. Our own injected frames come back too.
                    match pcap.recv() {
                        Ok(Some(frame)) => {
                            if let (Some((to, _)), true) = (peer, frame.len() >= 12 && frame[6..12] != mac) {
                                down += 1;
                                let _ = udp.send_to(&frame, to);
                            }
                        }
                        Ok(None) => {}
                        Err(e) => {
                            say(&msgs, format!("capture failed: {e}"));
                            break;
                        }
                    }
                    if peer.is_some() && report.elapsed() > Duration::from_secs(30) {
                        report = Instant::now();
                        say(&msgs, format!("frames: {up} from the phone, {down} to it"));
                    }
                }
            })
            .map_err(|e| e.to_string())?;
        Ok(Bridge { stop, messages })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    fn info_on(tcp_port: u16) -> Info {
        Info { mac: [1, 2, 3, 4, 5, 6], ip: [192, 168, 0, 9], keys: Keys { auth: [7; 16], cipher: [8; 24], iv_seed: [9; 8] }, tcp_port }
    }
    fn info() -> Info {
        info_on(4321)
    }

    #[test]
    fn info_round_trip() {
        let back = decode_info(&encode_info(&info())).unwrap();
        assert_eq!((back.mac, back.ip, back.keys, back.tcp_port), (info().mac, info().ip, info().keys, 4321));
        assert!(decode_info(&hello()).is_none());
    }

    /// The phone side against a stand-in bridge on loopback: hello, frames
    /// both ways, SENDTABLES and DICT over TCP.
    #[test]
    fn tunnel_against_fake_bridge() {
        let udp = UdpSocket::bind(("127.0.0.1", PORT)).expect("port 27091 free");
        let tcp = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let reply = encode_info(&info_on(tcp.local_addr().unwrap().port()));
        std::thread::spawn(move || {
            let mut buf = [0u8; 2048];
            loop {
                let (n, from) = udp.recv_from(&mut buf).unwrap();
                if buf[..n].starts_with(MAGIC) {
                    udp.send_to(&reply, from).unwrap();
                } else {
                    let mut echo = buf[..n].to_vec();
                    echo.reverse();
                    udp.send_to(&echo, from).unwrap();
                }
            }
        });
        std::thread::spawn(move || {
            for s in tcp.incoming() {
                let mut s = s.unwrap();
                let mut line = String::new();
                let mut b = [0u8; 1];
                while s.read(&mut b).unwrap() == 1 && b[0] != b'\n' {
                    line.push(b[0] as char);
                }
                let body: &[u8] = match line.as_str() {
                    "SENDTABLES" => b"tables",
                    "DICT c1m1_hotel" => b"a\0b",
                    _ => b"",
                };
                s.write_all(&(body.len() as u32).to_le_bytes()).unwrap();
                s.write_all(body).unwrap();
            }
        });
        let mut t = Tunnel::find(&[Ipv4Addr::LOCALHOST], || false).unwrap().unwrap();
        assert_eq!(t.info.mac, info().mac);
        t.send(&[1, 2, 3]).unwrap();
        let start = Instant::now();
        let got = loop {
            if let Some(f) = t.recv().unwrap() {
                break f;
            }
            assert!(start.elapsed() < Duration::from_secs(2));
        };
        assert_eq!(got, vec![3, 2, 1]);
        assert_eq!(t.sendtables().unwrap(), "tables");
        assert_eq!(t.dictionary("c1m1_hotel"), Some(vec!["a".to_string(), "b".to_string()]));
        assert_eq!(t.dictionary("missing"), None);
    }
}
