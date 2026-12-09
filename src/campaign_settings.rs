//! Installed mission metadata and local single-player launch settings.
use crate::source_assets::SourceAssets;
use bevy::prelude::*;
use l4d2_formats::kv::Kv;
use std::{
    io,
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Survivor {
    Ellis,
    Rochelle,
    Coach,
    Nick,
    Bill,
    Zoey,
    Francis,
    Louis,
}
impl Survivor {
    pub fn name(self) -> &'static str {
        match self {
            Self::Ellis => "Ellis",
            Self::Rochelle => "Rochelle",
            Self::Coach => "Coach",
            Self::Nick => "Nick",
            Self::Bill => "Bill",
            Self::Zoey => "Zoey",
            Self::Francis => "Francis",
            Self::Louis => "Louis",
        }
    }
    pub fn character(self) -> &'static str {
        match self {
            Self::Ellis => "mechanic",
            Self::Rochelle => "producer",
            Self::Coach => "coach",
            Self::Nick => "gambler",
            Self::Bill => "namvet",
            Self::Zoey => "teenangst",
            Self::Francis => "biker",
            Self::Louis => "manager",
        }
    }
    pub fn arms(self) -> String {
        let suffix = match self {
            Self::Bill => "bill",
            Self::Zoey => "zoey",
            Self::Francis => "francis",
            Self::Louis => "louis",
            _ => self.character(),
        };
        format!(
            "models/weapons/arms/v_arms_{suffix}{}.mdl",
            if matches!(self, Self::Bill | Self::Zoey | Self::Francis | Self::Louis) {
                ""
            } else {
                "_new"
            }
        )
    }
    pub fn parse(s: &str) -> Option<Self> {
        [
            Self::Ellis,
            Self::Rochelle,
            Self::Coach,
            Self::Nick,
            Self::Bill,
            Self::Zoey,
            Self::Francis,
            Self::Louis,
        ]
        .into_iter()
        .find(|x| x.name().eq_ignore_ascii_case(s))
    }
    pub fn roster(original: bool) -> [Self; 4] {
        if original {
            [Self::Bill, Self::Zoey, Self::Francis, Self::Louis]
        } else {
            [Self::Ellis, Self::Rochelle, Self::Coach, Self::Nick]
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Difficulty {
    Easy,
    Normal,
    Advanced,
    Expert,
}
impl Difficulty {
    pub const ALL: [Self; 4] = [Self::Easy, Self::Normal, Self::Advanced, Self::Expert];
    pub fn name(self) -> &'static str {
        match self {
            Self::Easy => "Easy",
            Self::Normal => "Normal",
            Self::Advanced => "Advanced",
            Self::Expert => "Expert",
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|x| x.name().eq_ignore_ascii_case(s))
    }
    // CDirector::GetZombieAttackDamage: 1 point x1/x2/x5/x20 by difficulty
    // (plain difficulty; z_use_next_difficulty_damage_factor is not read).
    /// A common's hit on a survivor after CTerrorPlayer::OnTakeDamage_Alive:
    /// incapacitated, z_attack_incapacitated_damage 10 x
    /// z_hit_incap_factor_<difficulty> (0.1 on Easy, else 1); standing,
    /// `claw` x z_hit_from_behind_factor 0.5 when the attacker is behind
    /// (flat facing . flat direction to attacker < z_hit_from_behind_cosine 0),
    /// then x z_hit_chainsawer_factor 0.5 while a chainsaw attack is active.
    /// `facing` and `to_attacker` are world vectors; only x/z count.
    pub fn common_hit(self, incapacitated: bool, chainsawing: bool, facing: bevy::math::Vec3, to_attacker: bevy::math::Vec3) -> f32 {
        if incapacitated {
            return 10. * if self == Self::Easy { 0.1 } else { 1. };
        }
        let flat = |v: bevy::math::Vec3| bevy::math::Vec2::new(v.x, v.z).normalize_or_zero();
        let behind = flat(facing).dot(flat(to_attacker)) < 0.;
        self.claw() * if behind { 0.5 } else { 1. } * if chainsawing { 0.5 } else { 1. }
    }
    pub fn claw(self) -> f32 {
        match self {
            Self::Easy => 1.,
            Self::Normal => 2.,
            Self::Advanced => 5.,
            Self::Expert => 20.,
        }
    }
}
#[derive(Resource, Clone, Debug)]
pub struct SessionSettings {
    pub map: PathBuf,
    pub survivor: Survivor,
    pub difficulty: Difficulty,
    pub original: bool,
}
#[derive(Clone)]
pub struct Chapter {
    pub name: String,
    pub map: PathBuf,
    pub image: String,
}
#[derive(Clone)]
pub struct Campaign {
    pub name: String,
    pub chapters: Vec<Chapter>,
    pub original: bool,
}
#[derive(Resource)]
pub struct Catalog {
    pub campaigns: Vec<Campaign>,
}
#[derive(Resource)]
pub struct Selection {
    pub campaign: usize,
    pub chapter: usize,
    pub survivor: Survivor,
    pub difficulty: Difficulty,
    pub open: Option<usize>,
    pub error: String,
}
impl Catalog {
    pub fn load(root: &Path) -> io::Result<Self> {
        let campaigns = Self::load_mode(root, "coop")?;
        if campaigns.is_empty() {
            return Err(io::Error::other("No installed cooperative campaigns found"));
        }
        Ok(Self { campaigns })
    }
    /// The Survival maps of every installed campaign (missions/campaignN.txt
    /// "modes" "survival"), grouped by campaign like the co-op chapters.
    pub fn survival(root: &Path) -> Vec<Campaign> {
        Self::mode_maps(root, "survival")
    }
    /// The maps a mission file lists for `mode` ("coop", "versus",
    /// "survival", "scavenge"), grouped by campaign.
    pub fn mode_maps(root: &Path, mode: &str) -> Vec<Campaign> {
        Self::load_mode(root, mode).unwrap_or_default()
    }
    fn load_mode(root: &Path, mode: &str) -> io::Result<Vec<Campaign>> {
        let mut assets = SourceAssets::new(root, vec![])?;
        let mut localized = std::collections::HashMap::new();
        for path in [
            "resource/l4d360ui_english.txt",
            "resource/l4d360ui_tu_english.txt",
        ] {
            let Ok(bytes) = assets.read(path) else {
                continue;
            };
            let text = if bytes.starts_with(&[255, 254]) {
                String::from_utf16_lossy(
                    &bytes[2..]
                        .chunks_exact(2)
                        .map(|b| u16::from_le_bytes([b[0], b[1]]))
                        .collect::<Vec<_>>(),
                )
            } else {
                String::from_utf8_lossy(&bytes).into_owned()
            };
            let language = Kv::parse(&text);
            if let Some(tokens) = language.get("lang").and_then(|v| v.get("Tokens")) {
                for token in tokens.children() {
                    if let Some(value) = token.as_str() {
                        localized.insert(token.key.to_ascii_lowercase(), value.to_owned());
                    }
                }
            }
        }
        let localize = |s: &str| {
            localized
                .get(&s.trim_start_matches('#').to_ascii_lowercase())
                .cloned()
                .unwrap_or_else(|| s.to_owned())
        };
        let mut campaigns = vec![];
        for index in 1..=14 {
            let Ok(bytes) = assets.read(&format!("missions/campaign{index}.txt")) else {
                continue;
            };
            let kv = Kv::parse(&String::from_utf8_lossy(&bytes));
            let Some(mission) = kv.get("mission") else {
                continue;
            };
            let Some(coop) = mission.get("modes").and_then(|v| v.get(mode)) else {
                continue;
            };
            let mut chapters = vec![];
            for entry in coop.children() {
                let Some(map) = entry.str("Map") else {
                    continue;
                };
                if let Some(path) = find_map(root, map).or_else(|| {
                    cfg!(target_os = "ios").then(|| root.join("left4dead2/maps").join(format!("{map}.bsp")))
                }) {
                    chapters.push(Chapter {
                        name: localize(entry.str("DisplayName").unwrap_or(map)),
                        map: path,
                        image: entry.str("Image").unwrap_or("maps/any").into(),
                    });
                }
            }
            if !chapters.is_empty() {
                campaigns.push(Campaign {
                    name: localize(mission.str("DisplayTitle").unwrap_or("Campaign")),
                    chapters,
                    original: mission.i32("survivor_set") == Some(1),
                });
            }
        }
        Ok(campaigns)
    }
    pub fn selection(&self, current: &SessionSettings) -> Selection {
        let (campaign, chapter) = self
            .campaigns
            .iter()
            .enumerate()
            .find_map(|(i, c)| {
                c.chapters
                    .iter()
                    .position(|ch| ch.map == current.map)
                    .map(|j| (i, j))
            })
            .unwrap_or((0, 0));
        Selection {
            campaign,
            chapter,
            survivor: current.survivor,
            difficulty: current.difficulty,
            open: None,
            error: String::new(),
        }
    }
}
pub fn find_map(root: &Path, name: &str) -> Option<PathBuf> {
    [
        "update",
        "left4dead2_dlc3",
        "left4dead2_dlc2",
        "left4dead2_dlc1",
        "left4dead2",
    ]
    .into_iter()
    .map(|m| root.join(m).join("maps").join(format!("{name}.bsp")))
    .find(|p| p.is_file())
}
pub fn from_args(path: &Path) -> SessionSettings {
    let args: Vec<_> = std::env::args().collect();
    let value = |flag: &str| {
        args.iter()
            .position(|a| a == flag)
            .and_then(|i| args.get(i + 1))
            .map(String::as_str)
    };
    SessionSettings {
        map: path.into(),
        survivor: value("--survivor")
            .and_then(Survivor::parse)
            .unwrap_or(Survivor::Ellis),
        difficulty: value("--difficulty")
            .and_then(Difficulty::parse)
            .unwrap_or(Difficulty::Normal),
        original: false,
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn roster_matches_survivor_assets() {
        for original in [false, true] {
            let roster = Survivor::roster(original);
            assert_eq!(roster.len(), 4);
            for s in roster {
                assert_eq!(Survivor::parse(s.name()), Some(s));
                assert!(s.arms().ends_with(".mdl"));
            }
        }
    }
    #[test]
    fn selection_tracks_map_and_settings() {
        let map = PathBuf::from("test.bsp");
        let c = Catalog {
            campaigns: vec![Campaign {
                name: "Test".into(),
                chapters: vec![Chapter {
                    name: "Chapter".into(),
                    map: map.clone(),
                    image: "maps/any".into(),
                }],
                original: false,
            }],
        };
        let s = c.selection(&SessionSettings {
            map,
            survivor: Survivor::Coach,
            difficulty: Difficulty::Expert,
            original: false,
        });
        assert_eq!((s.campaign, s.chapter), (0, 0));
        assert_eq!(s.survivor, Survivor::Coach);
        assert_eq!(s.difficulty, Difficulty::Expert);
    }
}
#[cfg(test)]
mod common_hit_tests {
    use super::Difficulty::*;
    use bevy::math::Vec3;
    #[test]
    fn commons_hit_by_difficulty_half_from_behind_and_flat_when_incapacitated() {
        let ahead = Vec3::NEG_Z;
        assert_eq!(Easy.common_hit(false, false, Vec3::NEG_Z, ahead), 1.);
        assert_eq!(Normal.common_hit(false, false, Vec3::NEG_Z, ahead), 2.);
        assert_eq!(Advanced.common_hit(false, false, Vec3::NEG_Z, ahead), 5.);
        assert_eq!(Expert.common_hit(false, false, Vec3::NEG_Z, ahead), 20.);
        assert_eq!(Expert.common_hit(false, false, Vec3::NEG_Z, Vec3::Z), 10.);
        // Exactly to the side is not "behind" (dot 0 is not below 0).
        assert_eq!(Expert.common_hit(false, false, Vec3::NEG_Z, Vec3::X), 20.);
        // Height does not count.
        assert_eq!(Normal.common_hit(false, false, Vec3::NEG_Z, Vec3::new(0., 5., 0.1)), 1.);
        assert_eq!(Easy.common_hit(true, false, Vec3::NEG_Z, Vec3::Z), 1.);
        assert_eq!(Expert.common_hit(true, false, Vec3::NEG_Z, Vec3::Z), 10.);
        // Chainsawing halves it again, behind or not, but not when down.
        assert_eq!(Expert.common_hit(false, true, Vec3::NEG_Z, Vec3::NEG_Z), 10.);
        assert_eq!(Expert.common_hit(false, true, Vec3::NEG_Z, Vec3::Z), 5.);
        assert_eq!(Normal.common_hit(true, true, Vec3::NEG_Z, Vec3::Z), 10.);
    }
}
