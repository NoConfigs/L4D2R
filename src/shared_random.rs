//! Source's prediction-shared random numbers, as weapon spread uses them.
//!
//! - `CUserCmd::random_seed` is `MD5_PseudoRandom(command_number) & 0x7fffffff`
//!   (in_main.cpp; tier1 checksum_md5.cpp: bytes 6..10 of the MD5 digest of
//!   the little-endian seed).
//! - `SharedRandomFloat(name, lo, hi, additional)` (game/shared/util_shared.cpp)
//!   reseeds a private `CUniformRandomStream` with the CRC32 of
//!   (random_seed, additional, name) and draws one float.
//! - `CUniformRandomStream` (vstdlib/random.cpp) is the Park-Miller minimal
//!   standard generator with a 32-entry Bays-Durham shuffle.

/// `MD5_PseudoRandom`: the four middle bytes (6..10) of MD5(seed).
pub fn md5_pseudo_random(seed: u32) -> u32 {
    let digest = md5(&seed.to_le_bytes());
    u32::from_le_bytes([digest[6], digest[7], digest[8], digest[9]])
}

/// The `random_seed` a client sends with user command `command_number`.
pub fn command_seed(command_number: u32) -> i32 {
    (md5_pseudo_random(command_number) & 0x7fff_ffff) as i32
}

/// `SeedFileLineHash`: CRC32 over the seed, the extra seed (both as native
/// little-endian ints) and the shared name without its terminator.
fn seed_hash(seed: i32, name: &str, additional: i32) -> i32 {
    let mut crc = crc32fast::Hasher::new();
    crc.update(&seed.to_le_bytes());
    crc.update(&additional.to_le_bytes());
    crc.update(name.as_bytes());
    crc.finalize() as i32
}

/// `SharedRandomFloat` for the command whose `random_seed` is `seed`.
pub fn shared_float(seed: i32, name: &str, lo: f32, hi: f32, additional: i32) -> f32 {
    UniformStream::new(seed_hash(seed, name, additional)).float(lo, hi)
}

/// `SharedRandomInt` for the command whose `random_seed` is `seed`.
pub fn shared_int(seed: i32, name: &str, lo: i32, hi: i32, additional: i32) -> i32 {
    UniformStream::new(seed_hash(seed, name, additional)).int(lo, hi)
}

const IA: i32 = 16807;
const IM: i32 = 2147483647;
const IQ: i32 = 127773;
const IR: i32 = 2836;
const NTAB: usize = 32;
const NDIV: i32 = 1 + (IM - 1) / NTAB as i32;
const AM: f64 = 1.0 / IM as f64;
const RNMX: f64 = 1.0 - 1.2e-7;

/// `CUniformRandomStream`.
#[derive(Clone)]
pub struct UniformStream {
    idum: i32,
    iy: i32,
    iv: [i32; NTAB],
}

impl UniformStream {
    /// `SetSeed`: a negative idum and an empty shuffle table.
    pub fn new(seed: i32) -> Self {
        Self { idum: if seed < 0 { seed } else { seed.wrapping_neg() }, iy: 0, iv: [0; NTAB] }
    }
    fn step(idum: i32) -> i32 {
        let k = idum / IQ;
        let next = IA.wrapping_mul(idum - k * IQ).wrapping_sub(IR.wrapping_mul(k));
        if next < 0 { next.wrapping_add(IM) } else { next }
    }
    /// `GenerateRandomNumber`.
    pub fn next(&mut self) -> i32 {
        if self.idum <= 0 || self.iy == 0 {
            self.idum = if self.idum.wrapping_neg() < 1 { 1 } else { self.idum.wrapping_neg() };
            for j in (0..NTAB + 8).rev() {
                self.idum = Self::step(self.idum);
                if j < NTAB {
                    self.iv[j] = self.idum;
                }
            }
            self.iy = self.iv[0];
        }
        self.idum = Self::step(self.idum);
        let mut j = self.iy / NDIV;
        if !(0..NTAB as i32).contains(&j) {
            j = (j % NTAB as i32) & 0x7fff_ffff;
        }
        self.iy = self.iv[j as usize];
        self.iv[j as usize] = self.idum;
        self.iy
    }
    /// `RandomFloat`: `AM * n` in double, clamped below 1, then the range in
    /// float arithmetic.
    pub fn float(&mut self, lo: f32, hi: f32) -> f32 {
        let unit = (AM * self.next() as f64).min(RNMX) as f32;
        unit * (hi - lo) + lo
    }
    /// `RandomInt`: rejection sampling over the inclusive range.
    pub fn int(&mut self, lo: i32, hi: i32) -> i32 {
        const MAX_RANDOM_RANGE: u32 = 0x7fff_ffff;
        let x = (hi.wrapping_sub(lo) as u32).wrapping_add(1);
        if x <= 1 || MAX_RANDOM_RANGE < x - 1 {
            return lo;
        }
        let max_acceptable = MAX_RANDOM_RANGE - ((MAX_RANDOM_RANGE + 1) % x);
        loop {
            let n = self.next() as u32;
            if n <= max_acceptable {
                return lo.wrapping_add((n % x) as i32);
            }
        }
    }
}

/// RFC 1321 MD5 of a short message.
fn md5(message: &[u8]) -> [u8; 16] {
    const S: [u32; 64] = [
        7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 5, 9, 14, 20, 5, 9, 14, 20, 5, 9,
        14, 20, 5, 9, 14, 20, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 6, 10, 15,
        21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21,
    ];
    let k: [u32; 64] = std::array::from_fn(|i| ((i as f64 + 1.).sin().abs() * 4294967296.) as u32);
    let mut data = message.to_vec();
    let bits = (message.len() as u64).wrapping_mul(8);
    data.push(0x80);
    while data.len() % 64 != 56 {
        data.push(0);
    }
    data.extend_from_slice(&bits.to_le_bytes());
    let mut h = [0x67452301u32, 0xefcdab89, 0x98badcfe, 0x10325476];
    for block in data.chunks(64) {
        let m: [u32; 16] = std::array::from_fn(|i| {
            u32::from_le_bytes([block[i * 4], block[i * 4 + 1], block[i * 4 + 2], block[i * 4 + 3]])
        });
        let [mut a, mut b, mut c, mut d] = h;
        for i in 0..64 {
            let (f, g) = match i / 16 {
                0 => ((b & c) | (!b & d), i),
                1 => ((d & b) | (!d & c), (5 * i + 1) % 16),
                2 => (b ^ c ^ d, (3 * i + 5) % 16),
                _ => (c ^ (b | !d), (7 * i) % 16),
            };
            let rotated = a.wrapping_add(f).wrapping_add(k[i]).wrapping_add(m[g]).rotate_left(S[i]);
            (a, d, c, b) = (d, c, b, b.wrapping_add(rotated));
        }
        for (x, y) in h.iter_mut().zip([a, b, c, d]) {
            *x = x.wrapping_add(y);
        }
    }
    let mut out = [0; 16];
    for (i, word) in h.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&word.to_le_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn md5_matches_rfc_1321_vectors() {
        let hex = |d: [u8; 16]| d.iter().map(|b| format!("{b:02x}")).collect::<String>();
        assert_eq!(hex(md5(b"")), "d41d8cd98f00b204e9800998ecf8427e");
        assert_eq!(hex(md5(b"abc")), "900150983cd24fb0d6963f7d28e17f72");
        assert_eq!(
            hex(md5(b"12345678901234567890123456789012345678901234567890123456789012345678901234567890")),
            "57edf4a22be3c955ac49da2e2107b67a"
        );
    }
    #[test]
    fn park_miller_minimal_standard_reaches_its_published_check_value() {
        // Park & Miller (1988): seeding 1 and stepping 10000 times gives
        // 1043618065.
        let mut idum = 1;
        for _ in 0..10000 {
            idum = UniformStream::step(idum);
        }
        assert_eq!(idum, 1043618065);
    }
    #[test]
    fn values_match_an_independent_reference_port() {
        // Reference values from tools/shared_random_reference.py (Python
        // hashlib/zlib and a line-by-line port of random.cpp).
        for (command, seed) in REFERENCE_SEEDS {
            assert_eq!(command_seed(*command), *seed, "command {command}");
        }
        for (seed, name, additional, value) in REFERENCE_FLOATS {
            let got = shared_float(*seed, name, -1., 1., *additional);
            assert_eq!(got.to_bits(), value.to_bits(), "{name} {seed} {additional}: {got} vs {value}");
        }
    }
    include!("shared_random_reference.rs");
    #[test]
    fn float_range_is_half_open_and_reseeding_repeats() {
        let a = shared_float(12345, "CTerrorGun::FireBullet HorizSpread", -2., 2., 0);
        assert_eq!(a, shared_float(12345, "CTerrorGun::FireBullet HorizSpread", -2., 2., 0));
        assert_ne!(a, shared_float(12345, "CTerrorGun::FireBullet VertSpread", -2., 2., 0));
        for seed in 0..500 {
            let v = shared_float(seed, "x", -3., 3., 0);
            assert!((-3. ..3.).contains(&v));
            let i = shared_int(seed, "HorizKickDir", 0, 100, 0);
            assert!((0..=100).contains(&i));
        }
    }
}
