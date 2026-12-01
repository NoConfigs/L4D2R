//! Named L4D2 game state on top of the decoded entity world: who is playing,
//! where everyone is, health / incapacitation / pins, held weapons, the
//! infected. This is what the rewrite's guest mode consumes.

use crate::entities::{PlayerInfo, StringTables, Value, World};

/// Player-shaped server classes (survivors, survivor bots, special infected).
pub const PLAYER_CLASSES: &[&str] =
    &["CTerrorPlayer", "SurvivorBot", "Boomer", "Charger", "Hunter", "Jockey", "Smoker", "Spitter", "Tank"];

pub const TEAM_SURVIVORS: i64 = 2;
pub const TEAM_INFECTED: i64 = 3;

/// L4D2 survivor characters (m_survivorCharacter).
pub fn survivor_name(character: i64) -> &'static str {
    match character {
        0 => "Nick",
        1 => "Rochelle",
        2 => "Coach",
        3 => "Ellis",
        4 => "Bill",
        5 => "Zoey",
        6 => "Francis",
        7 => "Louis",
        _ => "?",
    }
}

/// Networked entity handle -> entity index (11 index bits; all-ones = none).
pub fn handle_index(h: i64) -> Option<u32> {
    let h = h as u32;
    if h & 0x1F_FFFF == 0x1F_FFFF {
        return None;
    }
    let idx = h & 0x7FF;
    (idx != 0x7FF).then_some(idx)
}

#[derive(Debug, Clone, PartialEq)]
pub struct Player {
    pub entity: u32,
    pub class: String,
    pub name: String,
    pub xuid: u64,
    pub team: i64,
    pub character: i64,
    pub zombie_class: i64,
    pub health: i64,
    pub max_health: i64,
    /// Temporary health. The server sends the amount at `temp_health_time`
    /// and lets clients decay it; `GameState::settle` does that.
    pub temp_health: f32,
    pub temp_health_time: f32,
    pub incapacitated: bool,
    pub hanging: bool,
    pub alive: bool,
    pub ghost: bool,
    pub origin: [f32; 3],
    pub pitch: f32,
    pub yaw: f32,
    pub active_weapon: Option<String>,
    /// Special infected currently holding this survivor.
    pub pinned_by: Option<u32>,
    /// What holds them: "hunter", "smoker", "charger" or "jockey".
    pub pinned_kind: Option<&'static str>,
    /// The hold is a Charger's carry (the pummel follows about a second later).
    pub carried: bool,
    /// Attached to another entity (a Jockey riding, a survivor carried);
    /// `parent` is None while we do not have that entity.
    pub attached: bool,
    pub parent: Option<u32>,
    /// Offset from the parent, in world axes.
    pub parent_offset: [f32; 3],
    /// m_flMaxspeed: the speed the server moves them at now (units/s).
    pub max_speed: Option<f32>,
    /// m_flVelocityModifier (0..1): slowed by a hit. Our own player only.
    pub velocity_modifier: Option<f32>,
    /// Model path (modelprecache), when the dictionary is loaded.
    pub model: Option<String>,
    /// Weapon classes this player owns (weapon entities whose m_hOwner is them).
    pub weapons: Vec<String>,
    /// The same weapons with their entity indexes.
    pub weapon_ids: Vec<(u32, String)>,
    /// Bots: entity of the idle human waiting to take this bot back (0 = none).
    pub idle_human: i64,
    /// Playing sequence index on the model.
    pub sequence: i64,
    /// userinfo user id (game events name players by it).
    pub user_id: i32,
    /// Crouched (m_fFlags FL_DUCKING).
    pub ducked: bool,
    /// Exact origin when the server sends it (only for our own player).
    pub precise_origin: Option<[f32; 3]>,
    /// Observer mode and target entity (spectators).
    pub observer_mode: i64,
    pub observer_target: Option<u32>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Infected {
    pub entity: u32,
    pub class: String,
    pub origin: [f32; 3],
    pub model: Option<String>,
    /// Facing (Source yaw, degrees).
    pub yaw: f32,
    pub burning: bool,
    /// Playing sequence index on the model.
    pub sequence: i64,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct GameState {
    pub tick: u32,
    /// Server time of this snapshot (tick x interval; set by the client).
    pub server_time: f32,
    /// Game rules round times (server time; 0 = not set): Survival's clock.
    pub round_start: f32,
    pub round_end: f32,
    pub players: Vec<Player>,
    pub infected: Vec<Infected>,
    pub doors: Vec<Door>,
}

/// pain_pills_decay_rate: temporary health lost per second.
pub const TEMP_HEALTH_DECAY: f32 = 0.27;

/// Temporary health left at `now` of `amount` at `since` (server times).
pub fn temp_health_left(amount: f32, since: f32, now: f32) -> f32 {
    if since <= 0.0 || now <= since {
        return amount.max(0.0);
    }
    (amount - (now - since) * TEMP_HEALTH_DECAY).max(0.0)
}

impl GameState {
    /// Decay everyone's temporary health to `server_time` (call once).
    pub fn settle(&mut self) {
        let now = self.server_time;
        for p in &mut self.players {
            p.temp_health = temp_health_left(p.temp_health, p.temp_health_time, now);
        }
    }

    /// Where to draw a player. Whoever rides `ours` goes by our exact origin:
    /// our own cell origin sits on a 32-unit grid. None while they are
    /// attached to something we do not have (their origin is then an offset).
    pub fn position_of(&self, p: &Player, ours: Option<u32>) -> Option<[f32; 3]> {
        if !p.attached {
            return Some(p.origin);
        }
        let parent = p.parent?;
        if Some(parent) == ours {
            if let Some(me) = self.players.iter().find(|m| m.entity == parent) {
                let base = me.precise_origin.unwrap_or(me.origin);
                return Some([0, 1, 2].map(|i| base[i] + p.parent_offset[i]));
            }
        }
        Some(p.origin)
    }
}

/// Our own run speed as the server has it, from m_flMaxspeed.
///
/// That value follows our own input too (75 crouched, 85 walking) a round trip
/// late: taken as it is, it would keep us slow after letting go of crouch. So
/// the slow values count only once we have not been slow ourselves for a while.
#[derive(Debug, Clone, Default)]
pub struct SpeedLimit {
    /// When we were last crouched or walking.
    slow_at: Option<f64>,
}

impl SpeedLimit {
    /// Crouched 75, walking (or on the last health) 85.
    const SLOW: f32 = 85.5;
    /// Longer than a round trip.
    const SETTLE: f64 = 0.5;

    /// Run speed to use now, or None to go by our own rules.
    pub fn run_speed(&mut self, now: f64, max: Option<f32>, slow_input: bool) -> Option<f32> {
        if slow_input {
            self.slow_at = Some(now);
        }
        // Outside this range it is not a run: 1 while held, 900 as a spectator.
        let max = max.filter(|m| (50.0..=300.0).contains(m))?;
        let settling = self.slow_at.is_some_and(|t| now - t < Self::SETTLE);
        (max > Self::SLOW || !settling).then_some(max)
    }
}

/// The hit slowdown to move with: 1 when none was sent.
pub fn slowdown(modifier: Option<f32>) -> f32 {
    modifier.filter(|m| m.is_finite()).unwrap_or(1.0).clamp(0.1, 1.0)
}

/// Between a Charger's carry and its pummel neither attacker prop is set for
/// about a second (1.05 s measured), while the survivor still cannot move.
pub const CARRY_HOLD: f32 = 1.5;

/// Keeps a carried survivor pinned until the pummel starts.
#[derive(Debug, Clone, Default)]
pub struct PinHold {
    /// Survivor entity -> (Charger entity, server time of the last carry).
    carried: std::collections::HashMap<u32, (u32, f32)>,
}

impl PinHold {
    /// What holds `p` now, if anything.
    pub fn resolve(&mut self, gs: &GameState, p: &Player) -> Option<&'static str> {
        if !p.alive {
            self.carried.remove(&p.entity);
            return None;
        }
        if let Some(kind) = p.pinned_kind {
            match p.pinned_by.filter(|_| p.carried) {
                Some(by) => self.carried.insert(p.entity, (by, gs.server_time)),
                None => self.carried.remove(&p.entity),
            };
            return Some(kind);
        }
        let (by, at) = *self.carried.get(&p.entity)?;
        let lives = gs.players.iter().any(|c| c.entity == by && c.alive && c.team == TEAM_INFECTED);
        if lives && (0.0..=CARRY_HOLD).contains(&(gs.server_time - at)) {
            return Some("charger");
        }
        self.carried.remove(&p.entity);
        None
    }
}

/// A prop door (prop_door_rotating, checkpoint doors).
#[derive(Debug, Clone, PartialEq)]
pub struct Door {
    pub entity: u32,
    pub class: String,
    pub origin: [f32; 3],
    /// Source DoorState: 0 closed, 1 opening, 2 open, 3 closing, 4 ajar.
    pub state: i64,
}

fn int(w: &World, id: u32, name: &str) -> Option<i64> {
    w.prop(id, name).and_then(Value::as_int)
}
fn float(w: &World, id: u32, name: &str) -> Option<f32> {
    w.prop(id, name).and_then(Value::as_float)
}

fn model(w: &World, tables: &StringTables, id: u32) -> Option<String> {
    let i = int(w, id, "m_nModelIndex")?;
    tables.string("modelprecache", i as usize).map(str::to_string)
}

/// Player records from the `userinfo` table (entry n = entity n + 1).
pub fn player_infos(tables: &StringTables) -> Vec<Option<PlayerInfo>> {
    tables
        .get("userinfo")
        .map(|t| t.entries.iter().map(|(_, d)| d.as_deref().and_then(PlayerInfo::parse)).collect())
        .unwrap_or_default()
}

pub fn game_state(w: &World, tables: &StringTables) -> GameState {
    let infos = player_infos(tables);
    let mut ids: Vec<u32> = w.entities.keys().copied().collect();
    ids.sort_unstable();
    let mut gs = GameState { tick: w.tick, ..Default::default() };
    for id in ids {
        let Some(class) = w.class_name(id) else { continue };
        if PLAYER_CLASSES.contains(&class) {
            let info = infos.get(id as usize - 1).cloned().flatten();
            let weapon = int(w, id, "m_hActiveWeapon").and_then(handle_index).and_then(|i| w.class_name(i)).map(str::to_string);
            // Which attacker prop is set says what holds them (all specials are
            // CTerrorPlayer, so the class name cannot).
            let pin = [("m_pounceAttacker", "hunter"), ("m_tongueOwner", "smoker"), ("m_pummelAttacker", "charger"),
                       ("m_jockeyAttacker", "jockey"), ("m_carryAttacker", "charger")]
                .iter()
                .find_map(|(n, kind)| int(w, id, n).and_then(handle_index).map(|e| (e, *kind)));
            let pinned_by = pin.map(|(e, _)| e);
            let pinned_kind = pin.map(|(_, k)| k);
            let carried = pinned_by.is_some()
                && int(w, id, "m_carryAttacker").and_then(handle_index) == pinned_by
                && int(w, id, "m_pummelAttacker").and_then(handle_index).is_none();
            gs.players.push(Player {
                entity: id,
                class: class.to_string(),
                name: info.as_ref().map(|i| i.name.clone()).unwrap_or_default(),
                xuid: info.as_ref().map(|i| i.xuid).unwrap_or(0),
                user_id: info.as_ref().map(|i| i.user_id).unwrap_or(-1),
                ducked: int(w, id, "m_fFlags").unwrap_or(0) & 2 != 0,
                precise_origin: w.precise_origin(id),
                team: int(w, id, "m_iTeamNum").unwrap_or(0),
                character: int(w, id, "m_survivorCharacter").unwrap_or(-1),
                zombie_class: int(w, id, "m_zombieClass").unwrap_or(0),
                health: int(w, id, "m_iHealth").unwrap_or(0),
                max_health: int(w, id, "m_iMaxHealth").unwrap_or(0),
                temp_health: float(w, id, "m_healthBuffer").unwrap_or(0.0),
                temp_health_time: float(w, id, "m_healthBufferTime").unwrap_or(0.0),
                incapacitated: int(w, id, "m_isIncapacitated").unwrap_or(0) != 0,
                hanging: int(w, id, "m_isHangingFromLedge").unwrap_or(0) != 0,
                alive: int(w, id, "m_lifeState").unwrap_or(0) == 0,
                idle_human: int(w, id, "m_humanSpectatorEntIndex").unwrap_or(0),
                observer_mode: int(w, id, "m_iObserverMode").unwrap_or(0),
                sequence: int(w, id, "m_nSequence").unwrap_or(-1),
                observer_target: int(w, id, "m_hObserverTarget").and_then(|h| handle_index(h)),
                ghost: int(w, id, "m_isGhost").unwrap_or(0) != 0,
                origin: w.origin(id).unwrap_or_default(),
                pitch: float(w, id, "m_angEyeAngles[0]").unwrap_or(0.0),
                yaw: float(w, id, "m_angEyeAngles[1]").unwrap_or(0.0),
                active_weapon: weapon,
                pinned_by,
                pinned_kind,
                carried,
                attached: w.attached(id),
                parent: w.parent(id),
                parent_offset: w.offset_from_parent(id),
                max_speed: float(w, id, "m_flMaxspeed"),
                velocity_modifier: float(w, id, "m_flVelocityModifier"),
                model: model(w, tables, id),
                weapons: Vec::new(),
                weapon_ids: Vec::new(),
            });
        } else if class.contains("Door") && w.prop(id, "m_eDoorState").is_some() {
            gs.doors.push(Door { entity: id, class: class.to_string(), origin: w.origin(id).unwrap_or_default(),
                state: int(w, id, "m_eDoorState").unwrap_or(0) });
        } else if class == "CTerrorGameRulesProxy" {
            gs.round_start = float(w, id, "m_flRoundStartTime").unwrap_or(0.0);
            gs.round_end = float(w, id, "m_flRoundEndTime").unwrap_or(0.0);
        } else if class == "Infected" || class == "Witch" {
            gs.infected.push(Infected { entity: id, class: class.to_string(), origin: w.origin(id).unwrap_or_default(),
                model: model(w, tables, id),
                yaw: float(w, id, "m_angRotation[1]").unwrap_or(0.0),
                burning: int(w, id, "m_bIsBurning").unwrap_or(0) != 0,
                sequence: int(w, id, "m_nSequence").unwrap_or(-1) });
        }
    }
    // Owned weapons: weapon entities point at their owner.
    let mut owned: Vec<(u32, u32, String)> = Vec::new();
    for (&id, _) in &w.entities {
        let Some(class) = w.class_name(id) else { continue };
        if let Some(owner) = int(w, id, "m_hOwner").and_then(handle_index) {
            // Weapons only: view models are owned by the player too.
            if owner != 0 && !class.contains("ViewModel") {
                owned.push((owner, id, class.to_string()));
            }
        }
    }
    owned.sort();
    for p in &mut gs.players {
        p.weapon_ids = owned.iter().filter(|(o, _, _)| *o == p.entity).map(|(_, id, c)| (*id, c.clone())).collect();
        p.weapons = p.weapon_ids.iter().map(|(_, c)| c.clone()).collect();
    }
    gs
}

/// Rewrite / retail weapon name ("weapon_smg_silenced") for a 360 server class ("CSMG_Silenced").
pub fn weapon_name(class: &str) -> String {
    let special = match class {
        "CAssaultRifle" => Some("weapon_rifle"),
        "CSubMachinegun" => Some("weapon_smg"),
        "CSniperRifle" => Some("weapon_hunting_rifle"),
        "CMagnumPistol" => Some("weapon_pistol_magnum"),
        "CTerrorMeleeWeapon" => Some("weapon_melee"),
        "CFirstAidKit" => Some("weapon_first_aid_kit"),
        "CPainPills" => Some("weapon_pain_pills"),
        "CPipeBomb" => Some("weapon_pipe_bomb"),
        "CVomitJar" => Some("weapon_vomitjar"),
        "CGrenadeLauncher" => Some("weapon_grenade_launcher"),
        "CItemUpgradePackIncendiary" => Some("weapon_upgradepack_incendiary"),
        "CItemUpgradePackExplosive" => Some("weapon_upgradepack_explosive"),
        _ => None,
    };
    if let Some(s) = special {
        return s.to_string();
    }
    let base = class.strip_prefix('C').unwrap_or(class);
    format!("weapon_{}", base.to_ascii_lowercase())
}

/// Weapon slot (0 primary, 1 secondary, 2 throwable, 3 kit, 4 pills) of a weapon name.
pub fn weapon_slot(name: &str) -> u8 {
    match name {
        "weapon_pistol" | "weapon_pistol_magnum" | "weapon_melee" | "weapon_chainsaw" => 1,
        "weapon_molotov" | "weapon_pipe_bomb" | "weapon_vomitjar" => 2,
        "weapon_first_aid_kit" | "weapon_defibrillator" | "weapon_upgradepack_incendiary" | "weapon_upgradepack_explosive" => 3,
        "weapon_pain_pills" | "weapon_adrenaline" => 4,
        _ => 0,
    }
}
