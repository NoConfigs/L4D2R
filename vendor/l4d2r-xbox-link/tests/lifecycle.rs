//! Session lifecycle controls use synthetic keys/worlds; no captures or hardware.
use l4d2r_xbox_link::{bits::BitWriter, entities::{Schema, StringTables, World}, game,
    host::{GameSettings, HostMember, HostWorld, LobbyHost, SignonTemplate}, hostcore::HostCore,
    matchmaking::{self, Advert, Kv, Message, Player}, netchan::{Channel, Incoming},
    session::Association, xnet::{Keys, Packet}};

fn lobby() -> LobbyHost {
    LobbyHost::new(GameSettings { mode: "coop".into(), difficulty: "normal".into(),
        campaign: "L4D2C1".into(), chapter: 1, state: "lobby".into(), players: 1, slots: 4 },
        HostMember { xuid: 1, name: "host".into(), avatar: "coach".into(), dlcmask: 0, xnaddr: [0; 36] }, 42)
}
fn request(id: u64) -> Message {
    matchmaking::request_join_data(&Player { xuid: id, name: format!("player{id}"), xnaddr: [0; 36], dlcmask: 0 }, &[1; 8])
}
fn command(id: u64, avatar: &str) -> Kv { game::game_avatar_command(id, avatar) }

#[test]
fn choices_survive_later_joins_and_taken_characters_are_refused() {
    let mut l = lobby();
    l.join(&request(2)).unwrap();
    assert!(l.command(&command(2, "mechanic")).is_some());
    l.command(&game::game_ready_command(2, true)).unwrap();
    let reply = l.join(&request(3)).unwrap();
    assert_eq!(reply.str(&["SysSession::ReplyJoinData", "Settings", "Members", "machine1", "player0", "game", "Avatar"]), Some("mechanic"));
    assert_eq!(reply.str(&["SysSession::ReplyJoinData", "Settings", "Members", "machine1", "player0", "game", "ready"]), Some("yes"));
    assert!(l.command(&command(3, "mechanic")).is_none());
    assert!(l.command(&command(3, "coach")).is_none());
    assert!(l.command(&command(99, "gambler")).is_none());
}

#[test]
fn admission_rejects_full_wrong_version_and_unsupported_splits_without_mutation() {
    let mut l = lobby();
    let mut bad = request(2);
    bad.kv.set(&["SysSession::RequestJoinData", "Settings", "Members", "machine0", "tuver"], Kv::Str("old".into()));
    assert_eq!(l.join(&bad).unwrap().str(&["SysSession::ReplyJoinData", "error"]), Some("turequired"));
    let mut split = request(2);
    split.kv.set(&["SysSession::RequestJoinData", "Settings", "Members", "numPlayers"], Kv::Int(2));
    assert_eq!(l.join(&split).unwrap().str(&["SysSession::ReplyJoinData", "error"]), Some("n/a"));
    assert_eq!(l.player_count(), 1);
    for id in 2..=4 { l.join(&request(id)).unwrap(); }
    assert_eq!(l.join(&request(5)).unwrap().str(&["SysSession::ReplyJoinData", "error"]), Some("full"));
    assert_eq!(l.player_count(), 4);
    assert_eq!(l.remove_machine(3), vec![3]);
    assert_eq!(l.player_count(), 3);
    assert!(l.join(&request(5)).unwrap().get(&["SysSession::ReplyJoinData", "Settings"]).is_some());
}

fn host() -> (HostCore, Keys) {
    let keys = Keys { auth: [3; 16], cipher: [5; 24], iv_seed: [7; 8] };
    let mut l = lobby();
    let mut xnaddr = [0; 36];
    xnaddr[10..16].copy_from_slice(&[2, 0, 0, 0, 0, 1]);
    l.host.xnaddr = xnaddr;
    let advert = Advert { host_name: "host".into(), host_xuid: 1, host_xuid_online: 0,
        session_id: [1; 8], host_xnaddr: xnaddr, session_key: [9; 16], settings: l.settings.kv() };
    let world = HostWorld { world: World::new(Schema::from_text("").unwrap()), tables: StringTables::default() };
    (HostCore::new(keys.clone(), [2, 0, 0, 0, 0, 1], advert, l, SignonTemplate::default(), world), keys)
}
struct Client { assoc: Association, chan: Channel }
impl Client {
    fn join(h: &mut HostCore, keys: &Keys, id: u64) -> Self {
        let found = matchmaking::parse_game_details(&h.details()).unwrap();
        let (mut assoc, request) = Association::start(keys, &found, [2, 0, 0, 0, 0, id as u8]);
        let answer = h.on_frame(&request);
        let (frames, _) = assoc.receive(&answer[0]);
        for f in frames { h.on_frame(&f); }
        h.on_frame(&assoc.vdp(27027, 27027, &self::request(id).encode()));
        Self { assoc, chan: Channel::lobby() }
    }
    fn receive(&mut self, h: &mut HostCore) -> Vec<Kv> {
        let mut result = Vec::new();
        for frame in h.tick() {
            let (_, packets) = self.assoc.receive(&frame);
            for packet in packets {
                if let Packet::Data { encrypted, source_port: 27027, .. } = packet {
                    if let Incoming::Packet(r) = self.chan.receive(&encrypted) {
                        for b in r.reliable {
                            for msg in game::walk(&b, 0, b.len() * 8, true).0 {
                                if let game::Msg::KeyValues(kv) = msg { result.push(kv); }
                            }
                        }
                    }
                }
            }
        }
        h.on_frame(&self.assoc.vdp(27027, 27027, &self.chan.heartbeat()));
        result
    }
}

#[test]
fn host_broadcasts_members_and_choices_then_releases_departed_console() {
    let (mut h, keys) = host();
    let mut a = Client::join(&mut h, &keys, 2);
    a.receive(&mut h);
    let mut b = Client::join(&mut h, &keys, 3);
    assert!(a.receive(&mut h).iter().any(|m| m.int(&["SysSession::ReplyJoinData", "Settings", "Members", "numPlayers"]) == Some(3)));
    b.receive(&mut h);
    let mut w = BitWriter::new();
    game::write_lobby_kv(&mut w, &command(3, "mechanic"));
    b.chan.queue_reliable(&w);
    h.on_frame(&b.assoc.vdp(27027, 27027, &b.chan.send(&BitWriter::new())));
    assert!(a.receive(&mut h).iter().any(|m| m.str(&["SysSession::OnPlayerUpdated", "game", "Avatar"]) == Some("mechanic")));
    h.on_frame(&b.assoc.teardown().unwrap());
    assert_eq!(h.peers.len(), 1);
    assert_eq!(h.lobby.player_count(), 2);
    assert!(a.receive(&mut h).iter().any(|m| m.u64(&["SysSession::OnPlayerRemoved", "xuid"]) == Some(3)));
    let _reconnected = Client::join(&mut h, &keys, 3);
    assert_eq!(h.peers.len(), 2);
    assert_eq!(h.lobby.player_count(), 3);
}

#[test]
fn start_updates_discovery_and_late_join_authorization() {
    let (mut h, keys) = host();
    h.start();
    let details = matchmaking::parse_game_details(&h.details()).unwrap();
    assert_eq!(details.settings.as_ref().unwrap().str(&["Settings", "game", "state"]), Some("game"));
    let mut late = Client::join(&mut h, &keys, 2);
    assert!(late.receive(&mut h).iter().any(|m|
        m.str(&["SysSession::ReplyJoinData", "Settings", "game", "state"]) == Some("game")
        && m.u64(&["SysSession::ReplyJoinData", "Settings", "Server", "reservationid"]) == Some(42)));
}

#[test]
fn discovery_accepts_only_zero_padding_after_settings() {
    let (h, _) = host();
    let mut message = h.details();
    assert!(matchmaking::parse_game_details(&message).unwrap().settings.is_some());
    let end = message.binary.len() - 5;
    message.binary[end] = 1;
    assert!(matchmaking::parse_game_details(&message).unwrap().settings.is_none());
}
