//! Game modes as the game defines them: `scripts/gamemodes.txt` from the
//! player's own install (the update VPK), read at runtime.
//!
//! - Each mode names a base ("coop", "realism", "versus", "survival",
//!   "scavenge"), optional `playercontrolledzombies`, `singlechapter` and a
//!   `convar` block that retail sets over the base mode's convars when the
//!   mode starts (Realism's no-glows/no-rescue rules, the Versus tongue and
//!   pounce tuning, each mutation's tweaks).
//! - Mutations ("mutationN", "communityN") also run their own director
//!   script, `scripts/vscripts/<mode>.nuc`, as the challenge script.
//! - The main menu's mode carousel picks the mode (`menu_sync`); `--mode
//!   <name>` (or the older `--survival`, `--scavenge`, `--versus`,
//!   `--realism`, `--mutation <name>`) picks it for a `--game` start.
//! - Everything else asks this module: which map list the picker shows
//!   (`mission_key`), which entity patch and info_gamemode outputs a map
//!   loads with (`map_mode`), and the convar-driven rules (`flag`, `value`).
use bevy::prelude::*;
use std::sync::{Mutex, OnceLock, RwLock};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Base {
    #[default]
    Coop,
    Realism,
    Versus,
    Survival,
    Scavenge,
}
impl Base {
    pub fn parse(name: &str) -> Option<Self> {
        Some(match name.trim().to_ascii_lowercase().as_str() {
            "coop" => Self::Coop,
            "realism" => Self::Realism,
            "versus" => Self::Versus,
            "survival" => Self::Survival,
            "scavenge" => Self::Scavenge,
            _ => return None,
        })
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Coop => "coop",
            Self::Realism => "realism",
            Self::Versus => "versus",
            Self::Survival => "survival",
            Self::Scavenge => "scavenge",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mode {
    /// mp_gamemode: "coop", "realism", "mutation12", ...
    pub name: String,
    pub base: Base,
    /// The mode's `convar` block, in file order (lower-case names).
    pub convars: Vec<(String, String)>,
    /// Infected are played by people (Versus, Scavenge and their mutations).
    pub player_zombies: bool,
    /// One map per match (Survival, Scavenge).
    pub single_chapter: bool,
    pub max_players: u8,
}
impl Mode {
    fn base_only(base: Base) -> Self {
        Self {
            name: base.name().into(),
            base,
            player_zombies: matches!(base, Base::Versus | Base::Scavenge),
            single_chapter: matches!(base, Base::Survival | Base::Scavenge),
            max_players: if matches!(base, Base::Versus | Base::Scavenge) { 8 } else { 4 },
            convars: vec![],
        }
    }
    pub fn value(&self, convar: &str) -> Option<f32> {
        self.convars
            .iter()
            .rev()
            .find(|(k, _)| k.eq_ignore_ascii_case(convar))
            .and_then(|(_, v)| v.trim().parse().ok())
    }
    pub fn flag(&self, convar: &str) -> bool {
        self.value(convar).is_some_and(|v| v != 0.)
    }
    /// A mutation or community mode: it has its own director script.
    pub fn is_mutation(&self) -> bool {
        self.name.starts_with("mutation") || self.name.starts_with("community")
    }
    /// The competitive Versus rules: two teams, a round each, scores.
    pub fn versus_rules(&self) -> bool {
        self.player_zombies && self.base == Base::Versus
    }
    /// Survival Versus (mutation15): a Survival round per team.
    pub fn survival_versus(&self) -> bool {
        self.player_zombies && self.base == Base::Survival
    }
    /// Teams take turns: Versus, Survival Versus and Scavenge.
    pub fn team_rounds(&self) -> bool {
        self.player_zombies
    }
}

/// Parse `scripts/gamemodes.txt` ("GameModes" { "<mode>" { ... } }).
pub fn parse(text: &str) -> Vec<Mode> {
    let root = crate::kv::blocks(text);
    let Some(modes) = root.children.get("gamemodes") else {
        return vec![];
    };
    let tokens = crate::kv::tokens(text);
    // BTreeMap order loses the file's order; keep it from the tokens so the
    // mutation list reads as retail lists it.
    let order: Vec<String> = top_level_keys(&tokens);
    let mut out = vec![];
    for name in order {
        let Some(block) = modes.children.get(&name) else { continue };
        let Some(base) = block.values.get("base").and_then(|b| Base::parse(b)) else {
            continue;
        };
        let mut mode = Mode::base_only(base);
        mode.name = name.clone();
        mode.player_zombies = block.values.get("playercontrolledzombies").is_some_and(|v| v.trim() == "1");
        mode.single_chapter = block.values.get("singlechapter").is_some_and(|v| v.trim() == "1")
            || matches!(base, Base::Survival | Base::Scavenge);
        mode.max_players = block
            .values
            .get("maxplayers")
            .and_then(|v| v.trim().parse().ok())
            .unwrap_or(mode.max_players);
        mode.convars = convar_block(&tokens, &name);
        out.push(mode);
    }
    out
}
/// The mode names directly inside "GameModes", in file order.
fn top_level_keys(tokens: &[String]) -> Vec<String> {
    let mut out = vec![];
    let Some(start) = tokens.iter().position(|t| t.eq_ignore_ascii_case("gamemodes")) else {
        return out;
    };
    let mut depth = 0;
    let mut at = start + 1;
    while at < tokens.len() {
        match tokens[at].as_str() {
            "{" => depth += 1,
            "}" => {
                depth -= 1;
                if depth == 0 {
                    break;
                }
            }
            t if depth == 1 && tokens.get(at + 1).is_some_and(|n| n == "{") => out.push(t.to_ascii_lowercase()),
            _ => {}
        }
        at += 1;
    }
    out
}
/// One mode's `convar { name value ... }` pairs, in order. The KeyValues
/// block reader keeps one value per key; the order matters for repeats.
fn convar_block(tokens: &[String], mode: &str) -> Vec<(String, String)> {
    let mut out = vec![];
    // Find `<mode> {` at depth 1, then `convar {` inside it.
    let mut depth = 0;
    let mut at = 0;
    let mut inside = false;
    let mut mode_depth = 0;
    while at < tokens.len() {
        let t = tokens[at].as_str();
        match t {
            "{" => depth += 1,
            "}" => {
                depth -= 1;
                if inside && depth < mode_depth {
                    break;
                }
            }
            _ => {
                let opens = tokens.get(at + 1).is_some_and(|n| n == "{");
                if !inside && depth == 1 && opens && t.eq_ignore_ascii_case(mode) {
                    inside = true;
                    mode_depth = depth + 1;
                } else if inside && depth == mode_depth && opens && t.eq_ignore_ascii_case("convar") {
                    at += 2;
                    while at + 1 < tokens.len() && tokens[at] != "}" {
                        if tokens[at] == "{" {
                            break;
                        }
                        let name = tokens[at].to_ascii_lowercase();
                        // 360_-prefixed convars apply on the Xbox 360 only.
                        if !name.starts_with("360_") {
                            out.push((name, tokens[at + 1].clone()));
                        }
                        at += 2;
                    }
                    return out;
                }
            }
        }
        at += 1;
    }
    out
}

/// Built-in stand-ins when the install has no gamemodes.txt: the five base
/// modes with the convars their rules key off.
fn fallback() -> Vec<Mode> {
    let mut modes: Vec<Mode> = [Base::Coop, Base::Realism, Base::Versus, Base::Survival, Base::Scavenge]
        .into_iter()
        .map(Mode::base_only)
        .collect();
    modes[1].convars = [
        ("sv_disable_glow_survivors", "1"),
        ("sv_disable_glow_faritems", "1"),
        ("sv_rescue_disabled", "1"),
        ("z_non_head_damage_factor_multiplier", "0.5"),
        ("z_head_damage_causes_wounds", "1"),
        ("z_use_next_difficulty_damage_factor", "1"),
        ("z_witch_always_kills", "1"),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_string(), v.to_string()))
    .collect();
    modes
}

static TABLE: OnceLock<Vec<Mode>> = OnceLock::new();
static CURRENT: RwLock<Option<Mode>> = RwLock::new(None);
/// The mutation the MUTATION tile starts (the menu's mutation choice).
static MUTATION: Mutex<Option<String>> = Mutex::new(None);

/// The install's game modes (read once).
pub fn load(root: &std::path::Path) -> &'static [Mode] {
    let mut fresh = false;
    let table = TABLE.get_or_init(|| {
        fresh = true;
        let text = crate::source_assets::SourceAssets::new(root, vec![])
            .and_then(|mut a| a.read("scripts/gamemodes.txt"))
            .map(|b| String::from_utf8_lossy(&b).into_owned())
            .unwrap_or_default();
        let mut modes = parse(&text);
        for base in fallback() {
            if !modes.iter().any(|m| m.name == base.name) {
                modes.push(base);
            }
        }
        modes
    });
    // A mode picked before the table was read (command line) takes the
    // install's definition.
    if fresh {
        if let Some(name) = CURRENT.read().ok().and_then(|c| c.as_ref().map(|m| m.name.clone())) {
            if let Some(m) = table.iter().find(|m| m.name == name) {
                set(m.clone());
            }
        }
    }
    table
}
fn table() -> &'static [Mode] {
    TABLE.get().map_or(&[], |t| t.as_slice())
}
/// A mode by name, from the install's table, else a bare base mode.
pub fn find(name: &str) -> Option<Mode> {
    let name = name.trim().to_ascii_lowercase();
    table()
        .iter()
        .find(|m| m.name == name)
        .cloned()
        .or_else(|| fallback().into_iter().find(|m| m.name == name))
}
/// Every mutation and community mode the install defines, in file order.
pub fn mutations() -> Vec<Mode> {
    table().iter().filter(|m| m.is_mutation()).cloned().collect()
}
/// The mode a `--game` start asked for on the command line.
fn from_args() -> Option<Mode> {
    let args: Vec<String> = std::env::args().collect();
    if let Some(name) = args.windows(2).find(|a| a[0] == "--mode" || a[0] == "--mutation").map(|a| a[1].clone()) {
        return find(&name).or_else(|| {
            // An unknown mutation: its director script on a co-op base.
            let mut m = Mode::base_only(Base::Coop);
            m.name = name.to_ascii_lowercase();
            Some(m)
        });
    }
    for (flag, base) in [
        ("--survival", Base::Survival),
        ("--scavenge", Base::Scavenge),
        ("--versus", Base::Versus),
        ("--realism", Base::Realism),
    ] {
        if args.iter().any(|a| a == flag) {
            return find(base.name());
        }
    }
    None
}
/// The mode being played (or set up in the menu).
pub fn current() -> Mode {
    if let Some(m) = CURRENT.read().ok().and_then(|c| c.clone()) {
        return m;
    }
    let m = from_args().unwrap_or_else(|| find("coop").unwrap_or_default());
    if let Ok(mut c) = CURRENT.write() {
        *c = Some(m.clone());
    }
    m
}
pub fn set(mode: Mode) {
    if let Ok(mut c) = CURRENT.write() {
        if c.as_ref() != Some(&mode) {
            info!("Game mode: {} (base {})", mode.name, mode.base.name());
        }
        *c = Some(mode);
    }
}
pub fn base() -> Base {
    current().base
}
pub fn flag(convar: &str) -> bool {
    current().flag(convar)
}
pub fn value(convar: &str) -> Option<f32> {
    current().value(convar)
}

/// The main menu's mode carousel (game_menu MODES) as game modes: Realism
/// Versus is retail mutation12 and Survival Versus mutation15.
pub fn menu_mode_name(index: usize) -> String {
    match index {
        1 => mutation_choice(),
        2 => "realism".into(),
        3 => "versus".into(),
        4 => "mutation12".into(),
        5 => "survival".into(),
        6 => "mutation15".into(),
        7 => "scavenge".into(),
        _ => "coop".into(),
    }
}
/// The carousel tile for a mode (the lobby leader's mode on a guest).
pub fn menu_index(name: &str) -> usize {
    let name = name.to_ascii_lowercase();
    match name.as_str() {
        "realism" => 2,
        "versus" => 3,
        "mutation12" => 4,
        "survival" => 5,
        "mutation15" => 6,
        "scavenge" => 7,
        "coop" | "" => 0,
        _ => 1,
    }
}
/// A mode as a small number for lobby messages: the base modes 0..=4,
/// mutationN 100+N, communityN 200+N.
pub fn code(name: &str) -> u16 {
    let name = name.to_ascii_lowercase();
    let n = |prefix: &str| name.strip_prefix(prefix).and_then(|n| n.parse::<u16>().ok()).filter(|n| *n < 100);
    match name.as_str() {
        "realism" => 1,
        "versus" => 2,
        "survival" => 3,
        "scavenge" => 4,
        _ => n("mutation").map(|n| 100 + n).or_else(|| n("community").map(|n| 200 + n)).unwrap_or(0),
    }
}
pub fn name_of_code(code: u16) -> String {
    match code {
        1 => "realism".into(),
        2 => "versus".into(),
        3 => "survival".into(),
        4 => "scavenge".into(),
        100..=199 => format!("mutation{}", code - 100),
        200..=299 => format!("community{}", code - 200),
        _ => "coop".into(),
    }
}
/// A lobby leader's mode on a guest: the carousel tile, and the mutation
/// for the MUTATION tile.
pub fn follow_leader(code_value: u16) -> usize {
    let name = name_of_code(code_value);
    let index = menu_index(&name);
    if index == 1 {
        set_mutation_choice(&name);
    }
    index
}
/// The mutation the MUTATION tile plays.
pub fn mutation_choice() -> String {
    MUTATION
        .lock()
        .ok()
        .and_then(|m| m.clone())
        .or_else(|| mutations().first().map(|m| m.name.clone()))
        .unwrap_or_else(|| "mutation1".into())
}
/// Pick the mutation the MUTATION tile plays (the menu's mutation list).
pub fn set_mutation_choice(name: &str) {
    if let Ok(mut m) = MUTATION.lock() {
        *m = Some(name.to_ascii_lowercase());
    }
}

/// Which mission-file map list the picker shows (missions/campaignN.txt
/// "modes" key). Realism and co-op mutations play the co-op maps.
pub fn mission_key(mode: &Mode) -> &'static str {
    match mode.base {
        Base::Coop | Base::Realism => "coop",
        Base::Versus => "versus",
        Base::Survival => "survival",
        Base::Scavenge => "scavenge",
    }
}
/// The entity patch and info_gamemode outputs a map loads with.
pub fn map_mode() -> crate::bsp::MapMode {
    map_mode_of(&current())
}
pub fn map_mode_of(mode: &Mode) -> crate::bsp::MapMode {
    match mode.base {
        Base::Coop | Base::Realism => crate::bsp::MapMode::Campaign,
        Base::Versus => crate::bsp::MapMode::Versus,
        Base::Survival => crate::bsp::MapMode::Survival,
        Base::Scavenge => crate::bsp::MapMode::Scavenge,
    }
}
// ---- Convar-driven rules -------------------------------------------------

/// sv_disable_glow_survivors: no teammate outlines for survivors.
pub fn survivor_glows_disabled() -> bool {
    flag("sv_disable_glow_survivors")
}
/// sv_rescue_disabled: no rescue closets.
pub fn rescue_disabled() -> bool {
    flag("sv_rescue_disabled")
}
/// IsRealismMode: the mode's base is realism (Realism Versus, mutation12,
/// is based on versus and does not count).
pub fn realism() -> bool {
    current().base == Base::Realism
}
/// Infected::TraceAttack: no shotgun proximity bonus on the Witch in
/// Realism, mutation12 (Realism Versus) or mutation8 (Iron Man).
pub fn witch_shotgun_bonus() -> bool {
    let mode = current();
    !(mode.base == Base::Realism || mode.name == "mutation12" || mode.name == "mutation8")
}
/// z_non_head_damage_factor_multiplier: body shots on commons.
pub fn non_head_damage_multiplier() -> f32 {
    value("z_non_head_damage_factor_multiplier").filter(|v| v.is_finite() && *v >= 0.).unwrap_or(1.)
}
/// z_head_damage_causes_wounds: any headshot can cut a wound.
pub fn head_damage_causes_wounds() -> bool {
    flag("z_head_damage_causes_wounds")
}
/// z_witch_always_kills: a Witch's first hit kills on every difficulty.
pub fn witch_always_kills() -> bool {
    flag("z_witch_always_kills")
}
/// z_use_next_difficulty_damage_factor: body shots on infected are factored
/// as on the next difficulty up (read only in Infected::TraceAttack).
pub fn damage_difficulty(d: crate::campaign_settings::Difficulty) -> crate::campaign_settings::Difficulty {
    use crate::campaign_settings::Difficulty::*;
    if !flag("z_use_next_difficulty_damage_factor") {
        return d;
    }
    match d {
        Easy => Normal,
        Normal => Advanced,
        Advanced | Expert => Expert,
    }
}
/// sv_infinite_primary_ammo (mutation14 "Gib Fest"): the primary never
/// runs dry.
pub fn infinite_primary_ammo() -> bool {
    flag("sv_infinite_primary_ammo")
}
/// survivor_max_incapacitated_count (community5 "Death's Door": 0).
pub fn max_incaps() -> Option<u8> {
    value("survivor_max_incapacitated_count").filter(|v| *v >= 0.).map(|v| v as u8)
}
/// sv_permawipe (mutation8 "Iron Man"): a wipe ends the campaign.
pub fn permawipe() -> bool {
    flag("sv_permawipe")
}

/// Menu: the carousel's mode becomes the game mode, and the map picker
/// lists that mode's maps (missions "modes" "<key>").
pub(crate) fn menu_sync(
    frontend: Res<crate::game_menu::Frontend>,
    catalog: Option<ResMut<crate::campaign_settings::Catalog>>,
    selection: Option<ResMut<crate::campaign_settings::Selection>>,
    source: Option<Res<crate::game_ui::HudSource>>,
    mut lists: Local<std::collections::HashMap<&'static str, Vec<crate::campaign_settings::Campaign>>>,
    mut showing: Local<Option<&'static str>>,
) {
    if frontend.started {
        return;
    }
    let (Some(mut catalog), Some(source)) = (catalog, source) else { return };
    load(&source.0);
    let mode = find(&menu_mode_name(frontend.mode)).unwrap_or_default();
    let key = mission_key(&mode);
    set(mode);
    let shown = showing.unwrap_or("coop");
    if key == shown {
        return;
    }
    lists.entry("coop").or_insert_with(|| catalog.campaigns.clone());
    if !lists.contains_key(key) {
        let maps = crate::campaign_settings::Catalog::mode_maps(&source.0, key);
        lists.insert(key, maps);
    }
    // A mode the install has no maps for keeps the co-op list.
    let key = if lists[key].is_empty() { "coop" } else { key };
    if key == shown {
        return;
    }
    let maps = &lists[key];
    *showing = Some(key);
    catalog.campaigns = maps.clone();
    if let Some(mut sel) = selection {
        sel.campaign = sel.campaign.min(catalog.campaigns.len().saturating_sub(1));
        let chapters = catalog.campaigns.get(sel.campaign).map_or(1, |c| c.chapters.len());
        sel.chapter = sel.chapter.min(chapters.saturating_sub(1));
    }
}

pub fn install(app: &mut App) {
    app.add_systems(
        Update,
        menu_sync.after(crate::multiplayer::run).before(crate::game_menu::update),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    // A small stand-in in the file's shape (not the game's own file).
    const TABLE_TEXT: &str = r#"
    "GameModes"
    {
        "coop" { "base" "coop" "maxplayers" "4" "x360presence:" { "a" "1" } "hasdifficulty" "1" }
        "realism"
        {
            "base" "realism"
            // comment
            convar {
                sv_disable_glow_survivors 1
                z_non_head_damage_factor_multiplier 0.5
                z_witch_always_kills 1
                z_use_next_difficulty_damage_factor 1
            }
        }
        "versus" { "base" "versus" "maxplayers" "8" "playercontrolledzombies" "1"
            convar { "z_hunter_limit" 2 "360_z_mega_mob_size" 25 } }
        "mutation9" { "base" "coop" }
        "mutation15" { "base" "survival" "playercontrolledzombies" "1" convar { "z_smoker_limit" 2 } }
    }"#;

    #[test]
    fn parses_bases_flags_and_convars_in_order() {
        let modes = parse(TABLE_TEXT);
        let names: Vec<_> = modes.iter().map(|m| m.name.as_str()).collect();
        assert_eq!(names, ["coop", "realism", "versus", "mutation9", "mutation15"]);
        let realism = &modes[1];
        assert_eq!(realism.base, Base::Realism);
        assert!(realism.flag("sv_disable_glow_survivors"));
        assert_eq!(realism.value("z_non_head_damage_factor_multiplier"), Some(0.5));
        let versus = &modes[2];
        assert!(versus.versus_rules() && versus.max_players == 8);
        assert_eq!(versus.convars, vec![("z_hunter_limit".to_string(), "2".to_string())], "360_ convars are skipped");
        assert!(modes[3].is_mutation() && !modes[3].player_zombies);
        assert!(modes[4].survival_versus() && modes[4].single_chapter);
        assert!(modes[0].convars.is_empty());
    }

    #[test]
    fn menu_tiles_map_to_modes_and_back() {
        for (i, name) in [(0, "coop"), (2, "realism"), (3, "versus"), (4, "mutation12"), (5, "survival"), (6, "mutation15"), (7, "scavenge")] {
            assert_eq!(menu_mode_name(i), name);
            assert_eq!(menu_index(name), i);
        }
        assert_eq!(menu_index("mutation9"), 1);
        for name in ["coop", "realism", "versus", "survival", "scavenge", "mutation12", "community5"] {
            assert_eq!(name_of_code(code(name)), name);
        }
    }

    #[test]
    fn mission_lists_and_map_modes_follow_the_base() {
        let modes = parse(TABLE_TEXT);
        assert_eq!(mission_key(&modes[1]), "coop");
        assert_eq!(map_mode_of(&modes[1]), crate::bsp::MapMode::Campaign);
        assert_eq!(mission_key(&modes[2]), "versus");
        assert_eq!(map_mode_of(&modes[2]), crate::bsp::MapMode::Versus);
        assert_eq!(map_mode_of(&modes[4]), crate::bsp::MapMode::Survival);
    }

    #[test]
    fn fallback_realism_keeps_its_rules() {
        let realism = fallback().into_iter().find(|m| m.name == "realism").unwrap();
        assert!(realism.flag("sv_rescue_disabled") && realism.flag("z_witch_always_kills"));
    }
}
