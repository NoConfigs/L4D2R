//! Pre-game lobby, laid out from retail resource/ui/l4d360ui/gamelobby.res
//! (PC entries) with the retail strings from l4d360ui_english.txt: title
//! ("CAMPAIGN LOBBY"), leader line, campaign picture in its frame, five
//! yellow summary lines, the button column (EDIT GAME SETTINGS, CHOOSE
//! CHARACTER, INVITE FRIENDS, PERMISSIONS, LEAVE LOBBY, START THE GAME),
//! the four player slots and the lobby chat ("Say:").
//!
//! The flyouts follow the retail .res files: DropDownCoopCharacters (the
//! four survivors and Random beside a hero portrait), DropDownLobbyGameAccess
//! (PC: Friends-Only and Public) and DropDownLobbySteamPlayer(Leader) (a
//! player's name: Send Message, View Steam ID, Mute Player and, for the
//! leader, Kick Player). The title and summary lines follow the game mode
//! (LobbyDetailsSummary). Only the leader may edit the settings, change the
//! access or start, so a guest sees those buttons disabled.
//!
//! Offline the lobby holds the local player and three open slots ("Player
//! Slot Available"); multiplayer.rs fills in the members while online.
//!
//! The 480-line retail coordinates convert to this menu's 1280 x 720 canvas
//! as x' = 640 + 1.5 * (x - c), y' = 1.5 * (y + 20) (the frame is centred).
use super::*;
use crate::game_chat::{ChatHistory, ChatLine, Team};
use bevy::input::keyboard::KeyboardInput;

/// L4D360UI_Access_*: who may join.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub(crate) enum Access {
    #[default]
    Public,
    Friends,
    Private,
}
impl Access {
    /// The PC PERMISSIONS flyout (DropDownLobbyGameAccess.res, $WIN32):
    /// BtnFriends above BtnPublic; BtnPrivate is Xbox only.
    pub(crate) const FLYOUT: [Access; 2] = [Access::Friends, Access::Public];
    fn label(self) -> &'static str {
        match self {
            Access::Public => "Public Game",
            Access::Friends => "Friends-Only Game",
            Access::Private => "Private Game",
        }
    }
    /// L4D360UI_Lobby_Access_Changed_*.
    fn changed(self) -> &'static str {
        match self {
            Access::Public => "Game is now public.",
            Access::Friends => "Game is now friends-only.",
            Access::Private => "Game is now private.",
        }
    }
}

/// The lobby's game mode (LobbyDetailsSummary.res keys).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LobbyMode {
    Coop,
    Realism,
    Versus,
    Survival,
    Scavenge,
}
impl LobbyMode {
    /// From the main menu's mode carousel (game_menu MODES).
    pub(crate) fn from_menu(mode: usize) -> Self {
        match mode {
            2 => LobbyMode::Realism,
            3 | 4 => LobbyMode::Versus,
            m if m == crate::survival::MODE_INDEX || m == 6 => LobbyMode::Survival,
            7 => LobbyMode::Scavenge,
            _ => LobbyMode::Coop,
        }
    }
    /// L4D360UI_Lobby_Title_*.
    fn title(self) -> &'static str {
        match self {
            LobbyMode::Coop => "CAMPAIGN LOBBY",
            LobbyMode::Realism => "REALISM LOBBY",
            LobbyMode::Versus => "VERSUS LOBBY",
            LobbyMode::Survival => "SURVIVAL LOBBY",
            LobbyMode::Scavenge => "SCAVENGE LOBBY",
        }
    }
}

/// The five yellow summary lines (LobbyDetailsSummary.res): each mode lists
/// its entries in order and the unused lines stay empty. Co-op and Realism:
/// access, difficulty, campaign, chapter, server; Versus: access, campaign,
/// chapter, server; Survival: access, difficulty, chapter, server; Scavenge:
/// access, difficulty, chapter, rounds, server.
pub(crate) fn summary_lines(
    mode: LobbyMode,
    access: &str,
    difficulty: crate::campaign_settings::Difficulty,
    campaign: &str,
    chapter: &str,
    server: &str,
) -> [String; 5] {
    // L4D360UI_Difficulty_*_coop / _realism; Survival and Versus name the
    // mode (L4D360UI_Lobby_Survival / _Versus).
    let difficulty = match mode {
        LobbyMode::Coop => format!("Campaign - {}", difficulty.name()),
        LobbyMode::Realism => format!("Realism - {}", difficulty.name()),
        LobbyMode::Survival => "Survival".to_string(),
        LobbyMode::Versus => "Versus".to_string(),
        LobbyMode::Scavenge => "Scavenge".to_string(),
    };
    let lines: Vec<String> = match mode {
        LobbyMode::Coop | LobbyMode::Realism => {
            vec![access.into(), difficulty, campaign.into(), chapter.into(), server.into()]
        }
        LobbyMode::Versus => vec![access.into(), campaign.into(), chapter.into(), server.into()],
        LobbyMode::Survival => vec![access.into(), difficulty, chapter.into(), server.into()],
        LobbyMode::Scavenge => vec![access.into(), difficulty, chapter.into(), String::new(), server.into()],
    };
    let mut out: [String; 5] = Default::default();
    for (slot, line) in out.iter_mut().zip(lines) {
        *slot = line;
    }
    out
}

/// CHOOSE CHARACTER entries in retail order (DropDownCoopCharacters.res:
/// Gambler, Producer, Coach, Mechanic, then Random). The original
/// campaigns' survivors take the same places (Bill, Zoey, Louis, Francis:
/// the characters each L4D2 survivor stands in for).
pub(crate) fn character_rows(original: bool) -> [crate::campaign_settings::Survivor; 4] {
    use crate::campaign_settings::Survivor;
    if original {
        [Survivor::Bill, Survivor::Zoey, Survivor::Louis, Survivor::Francis]
    } else {
        [Survivor::Nick, Survivor::Rochelle, Survivor::Coach, Survivor::Ellis]
    }
}
/// The CHOOSE CHARACTER entry for Random.
pub(crate) const RANDOM_ROW: u8 = 4;

/// The hero portrait (HeroPortrait) for a character entry: the lobby
/// pictures for The Passing's cast, the L4D1 select pictures for the
/// original survivors, select_random for Random.
fn hero_key(survivor: Option<crate::campaign_settings::Survivor>) -> String {
    use crate::campaign_settings::Survivor;
    match survivor {
        None => "select_random".into(),
        Some(s @ (Survivor::Bill | Survivor::Zoey | Survivor::Francis | Survivor::Louis)) => {
            format!("select_{}", s.name().to_ascii_lowercase())
        }
        Some(s) => format!("s_panel_lobby_{}", s.character()),
    }
}

#[derive(Resource, Default)]
pub(crate) struct Lobby {
    pub access: Access,
    pub chat: ChatHistory,
    pub input: String,
    /// Open drop-down: 0 character, 1 permissions.
    pub open: Option<u8>,
    /// The local player has "joined" (the joined notice was posted).
    pub joined: bool,
    /// Signals for multiplayer.rs: the lobby was just created, left, or
    /// started by us (the leader).
    pub created: bool,
    pub left: bool,
    pub started: bool,
    /// Set by multiplayer.rs when the leader starts: run START GAME here.
    pub pending_start: bool,
    /// Lobby chat lines we typed, for multiplayer.rs to send.
    pub outgoing: Vec<String>,
    /// Filled by multiplayer.rs while online: (name, survivor, SteamID64 or
    /// 0) per member, leader first.
    pub members: Vec<(String, String, u64)>,
    pub leader: String,
    /// We joined someone else's lobby (only the leader starts and edits).
    pub client: bool,
    /// "connect" address to share while hosting.
    pub address: String,
    /// Session ids of `members` (same order) and our own, for Kick Player.
    pub member_ids: Vec<u32>,
    /// Which of `members` have Random: shown as "?", holding nobody.
    pub member_random: Vec<bool>,
    /// We chose a survivor; until then (and after choosing Random) we are
    /// "random", the lobby's default Game/avatar.
    pub chosen: bool,
    /// The cast our Random pick was made from (`roll`).
    pub rolled: Option<bool>,
    pub my_id: u32,
    /// Players the leader kicked, for multiplayer.rs.
    pub kick: Vec<u32>,
    /// The player row whose flyout is open (with `open` Some(PLAYER_DROP)).
    pub player_slot: usize,
}

/// `Lobby::open` value of the player flyout.
pub(crate) const PLAYER_DROP: u8 = 2;

/// Sets the access from the PERMISSIONS flyout and posts the change in the
/// lobby chat (L4D360UI_Lobby_Access_Changed_*).
pub(crate) fn set_access(lobby: &mut Lobby, access: Access, now: f64) {
    lobby.open = None;
    if lobby.access == access {
        return;
    }
    lobby.access = access;
    lobby.chat.push(ChatLine {
        prefix: String::new(),
        name: String::new(),
        text: access.changed().into(),
        team: Team::Survivor,
        notice: true,
        at: now,
    });
}

/// A seed for a Random pick. Windows' clock steps in 100 ns, so plain
/// nanoseconds are always a multiple of four (always the first survivor).
pub(crate) fn pick_seed() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos() as u64 / 100)
}

/// Makes our Random pick, once for each lobby and cast: the survivor we
/// play unless we choose one.
pub(crate) fn roll(lobby: &mut Lobby, original: bool, seed: u64) -> Option<crate::campaign_settings::Survivor> {
    if !lobby.joined || lobby.chosen || lobby.rolled == Some(original) {
        return None;
    }
    lobby.rolled = Some(original);
    let pick = pick_character(lobby, original, RANDOM_ROW, seed);
    println!("Lobby: Random is {pick:?}");
    pick
}

/// How many player rows are filled; offline the lobby holds just us.
fn player_count(lobby: &Lobby) -> usize {
    lobby.members.len().max(1)
}

/// The survivor a player row shows; None for Random.
fn shown_survivor(lobby: &Lobby, mine: crate::campaign_settings::Survivor, slot: usize) -> Option<crate::campaign_settings::Survivor> {
    let Some((_, name, _)) = lobby.members.get(slot) else {
        return lobby.chosen.then_some(mine);
    };
    if lobby.member_random.get(slot) == Some(&true) {
        return None;
    }
    crate::campaign_settings::Survivor::parse(name)
}

/// Survivors other players hold (online), which CHOOSE CHARACTER refuses.
pub(crate) fn taken(lobby: &Lobby) -> Vec<String> {
    lobby
        .members
        .iter()
        .zip(&lobby.member_ids)
        .enumerate()
        .filter(|(i, (_, id))| **id != lobby.my_id && lobby.member_random.get(*i) != Some(&true))
        .map(|(_, ((_, survivor, _), _))| survivor.to_ascii_lowercase())
        .collect()
}

/// A CHOOSE CHARACTER entry: the survivor (Random picks a free one), or
/// None when the survivor is taken (or every one is).
pub(crate) fn pick_character(
    lobby: &Lobby,
    original: bool,
    row: u8,
    seed: u64,
) -> Option<crate::campaign_settings::Survivor> {
    let taken = taken(lobby);
    let rows = character_rows(original);
    let free: Vec<_> = rows.iter().copied().filter(|s| !taken.contains(&s.name().to_ascii_lowercase())).collect();
    if row == RANDOM_ROW {
        return (!free.is_empty()).then(|| free[(seed % free.len() as u64) as usize]);
    }
    rows.get(row as usize).copied().filter(|s| free.contains(s))
}

/// What the player flyout offers on `slot`: (send message, view Steam ID,
/// kick). The leader's flyout adds Kick Player on the others' rows.
pub(crate) fn player_options(lobby: &Lobby, slot: usize) -> Option<(u64, bool)> {
    let steam = if lobby.members.is_empty() {
        (slot == 0).then(|| crate::steam::me().unwrap_or(0))?
    } else {
        lobby.members.get(slot)?.2
    };
    let kick = !lobby.client
        && lobby.member_ids.get(slot).is_some_and(|id| *id != lobby.my_id);
    Some((steam, kick))
}

#[derive(Component)]
pub(crate) struct LobbyText(u8);
#[derive(Component)]
pub(crate) struct LobbyPoster;
#[derive(Component)]
pub(crate) struct LobbySlot(usize);
#[derive(Component)]
pub(crate) struct LobbyChatLine(usize);
/// Ready box and speaker of a player row (hidden on open slots).
#[derive(Component)]
pub(crate) struct LobbySlotPart(usize);
/// A player row's portrait (ImgPlayerPortrait) or avatar (PnlGamerPic) box.
#[derive(Component)]
pub(crate) struct LobbySlotBox {
    slot: usize,
    avatar: bool,
}
/// The picture in that box.
#[derive(Component)]
pub(crate) struct LobbySlotPicture {
    slot: usize,
    avatar: bool,
}
/// "Player Slot Available" on an open row.
#[derive(Component)]
pub(crate) struct LobbySlotAd(usize);
#[derive(Component)]
pub(crate) struct LobbyChatInput;
#[derive(Component)]
pub(crate) struct LobbyDrop(u8);
/// A flyout entry whose enabled and disabled looks swap: (drop, row,
/// enabled look).
#[derive(Component)]
pub(crate) struct LobbyFlyoutRow(u8, u8, bool);
/// The CHOOSE CHARACTER hero portrait and its pictures.
#[derive(Component)]
pub(crate) struct LobbyHero(std::collections::HashMap<String, Handle<Image>>);
/// Buttons only the lobby leader may use (EDIT GAME SETTINGS, PERMISSIONS,
/// START THE GAME): disabled for guests.
#[derive(Component)]
pub(crate) struct LeaderOnly;
/// A drop-down button, widened to OpenButtonWidth (230) while open.
#[derive(Component)]
pub(crate) struct LobbyDropButton(u8);

/// Text fields filled by `presentation`.
const TITLE: u8 = 0;
const LEADER: u8 = 1;
const SUMMARY: u8 = 2; // ..= 6
const SLOTS: usize = 4;
const CHAT_LINES: usize = 5;

/// The GameLobby frame is 440 lines tall, centred on the 480-line screen,
/// so every control sits 20 lines below its .res ypos (checked against a
/// retail 1920 x 1080 capture).
const FRAME_Y: f32 = 20.;

/// Retail 480-line PC coordinates centred on c, inside the frame.
fn r(x: f32, y: f32, w: f32, h: f32) -> Node {
    rect(640. + 1.5 * x, 1.5 * (y + FRAME_Y), 1.5 * w, 1.5 * h)
}

fn small(font: &Handle<Font>, size: f32) -> TextFont {
    TextFont {
        font: bevy::text::FontSource::Handle(font.clone()),
        font_size: FontSize::Vh(size / 7.2),
        ..default()
    }
}

/// One 720-line pixel (vgui draws 1-pixel lines at any resolution; this
/// scales with the window like the rest of the menu).
fn line_px(n: f32) -> Val {
    vh(n / 7.2)
}

/// l4d360uischeme TextYellow.
const TEXT_YELLOW: Color = Color::srgb(110. / 255., 110. / 255., 84. / 255.);
/// Player names (retail capture: grey ~140).
const SLOT_GREY: Color = Color::srgb(145. / 255., 145. / 255., 145. / 255.);
/// CPlayerItem::Paint: the portrait and avatar boxes (80 grey, two 1-pixel
/// outlines), and the empty slot's and voice status's text (100 grey).
const BOX_GREY: Color = Color::srgb(80. / 255., 80. / 255., 80. / 255.);
const BOX_LINE: f32 = 2.;
const EMPTY_GREY: Color = Color::srgb(100. / 255., 100. / 255., 100. / 255.);
/// Chat box outline and divider (retail capture: grey ~60).
const CHAT_LINE: Color = Color::srgb(64. / 255., 64. / 255., 64. / 255.);
/// Player row: SurvivorListItem is 28 tall; rows are 32 apart. The first
/// starts at y 110 (GplSurvivors y 100 plus its inset), x c+38.
const ROW_X: f32 = 38.;
const ROW_Y: f32 = 110.;
const ROW_STEP: f32 = 32.;

/// A chat scroll-bar button (chatscheme: 12 wide, ScrollBarGrey with the
/// raised ScrollBarButtonBorder and a ScrollBarHilight arrow).
fn scroll_button(commands: &mut Commands, parent: Entity, node: Node, up: bool) {
    let button = commands
        .spawn((
            Node {
                border: UiRect::all(line_px(1.)),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                ..node
            },
            BackgroundColor(Color::srgba(51. / 255., 51. / 255., 51. / 255., 192. / 255.)),
            BorderColor {
                top: Color::srgb(110. / 255., 110. / 255., 110. / 255.),
                left: Color::srgb(110. / 255., 110. / 255., 110. / 255.),
                bottom: Color::srgb(38. / 255., 38. / 255., 38. / 255.),
                right: Color::srgb(38. / 255., 38. / 255., 38. / 255.),
            },
            ChildOf(parent),
        ))
        .id();
    // The arrow: four rows narrowing to a point.
    let rows: [f32; 4] = if up { [1., 3., 5., 7.] } else { [7., 5., 3., 1.] };
    for w in rows {
        commands.spawn((
            Node { width: line_px(w), height: line_px(1.), ..default() },
            BackgroundColor(Color::srgb(110. / 255., 110. / 255., 110. / 255.)),
            ChildOf(button),
        ));
    }
}

pub(super) fn setup(
    commands: &mut Commands,
    root: Entity,
    font: &Handle<Font>,
    chat_font: &Handle<Font>,
    assets: &mut SourceAssets,
    images: &mut Assets<Image>,
) {
    let panel = commands
        .spawn((
            Node {
                width: percent(100.),
                height: percent(100.),
                display: Display::None,
                ..default()
            },
            PageNode(Page::Lobby),
            ChildOf(root),
        ))
        .id();
    // ImgBackground (L4DMenuBackground) darkens the menu scene with no hard
    // edges. Brightness down a retail capture: a dark strip under the
    // title, the scene dimmed to about half, then near-black from below
    // the summary down.
    commands.spawn((
        band(0., 720.),
        BackgroundGradient::from(LinearGradient {
            angle: LinearGradient::TO_BOTTOM,
            stops: [(0.85, 0.), (0.85, 5.), (0.55, 9.), (0.55, 30.), (0.88, 46.), (0.97, 70.), (0.97, 100.)]
                .iter()
                .map(|&(alpha, at)| ColorStop::percent(Color::BLACK.with_alpha(alpha), at))
                .collect(),
            color_space: InterpolationColorSpace::Srgba,
        }),
        ChildOf(panel),
    ));
    // Frame title at the top left (retail capture: x 86, caps 46-62 lines).
    commands.spawn((Text::new("CAMPAIGN LOBBY"), small(font, 36.), rect(129., 60., 600., 40.), LobbyText(TITLE), ChildOf(panel)));
    // LblLeaderLine: 32 tall, text centred vertically.
    commands.spawn((
        Text::new(""),
        small(font, 20.),
        TextColor(Color::WHITE),
        r(-240., 108., 275., 16.),
        LobbyText(LEADER),
        ChildOf(panel),
    ));
    commands.spawn((ImageNode::default(), r(-244., 132., 125., 65.), LobbyPoster, ChildOf(panel)));
    let frame = image(assets, images, "materials/vgui/campaignframe.vtf");
    commands.spawn((ImageNode::new(frame), r(-250., 125., 158., 79.), ChildOf(panel)));
    for line in 0..5u8 {
        commands.spawn((
            Text::new(""),
            small(font, 19.),
            TextColor(TEXT_YELLOW),
            r(-105., 128. + 15. * line as f32, 240., 16.),
            LobbyText(SUMMARY + line),
            ChildOf(panel),
        ));
    }
    // Button column: icons at c-255, buttons at c-240, 180 x 15.
    let rows: [(&str, &str, f32, ButtonAction); 6] = [
        ("icon_button_settings", "EDIT GAME SETTINGS", 206., ButtonAction::EditLobbySettings),
        ("icon_button_character", "CHOOSE CHARACTER", 226., ButtonAction::LobbyDrop(0)),
        ("icon_button_friends", "INVITE FRIENDS", 246., ButtonAction::LobbyInvite),
        ("icon_button_permissions", "PERMISSIONS", 266., ButtonAction::LobbyDrop(1)),
        // L4D360UI_Lobby_LeaveLobby
        ("icon_button_arrow_left", "LEAVE THIS LOBBY", 286., ButtonAction::LeaveLobby),
        ("icon_button_arrow_right", "START THE GAME", 306., ButtonAction::LobbyStart),
    ];
    for (icon, label, y, action) in rows {
        let icon = image(assets, images, &format!("materials/vgui/{icon}.vtf"));
        commands.spawn((ImageNode::new(icon), r(-255., y, 15., 15.), ChildOf(panel)));
        if matches!(action, ButtonAction::LobbyStart) {
            // BtnStartGame fgcolor_override 255 12 12 (PC). Not a Hybrid
            // button: its hover painting would replace the red.
            let button = commands
                .spawn((
                    Button,
                    r(-240., y, 180., 15.),
                    BackgroundColor(Color::NONE),
                    Action(action),
                    LobbyStartButton,
                    LeaderOnly,
                    ChildOf(panel),
                ))
                .id();
            commands.spawn((Text::new(label), small(font, 19.), TextColor(START_RED), ChildOf(button)));
        } else {
            // The drop-down buttons (DropDownButton style) paint the open
            // state while their flyout shows.
            let style = if matches!(action, ButtonAction::LobbyDrop(_)) { Hybrid::Main } else { Hybrid::Flyout };
            let button = hybrid_button(commands, panel, label, font, r(-240., y, 180., 15.), action, style);
            if let ButtonAction::LobbyDrop(drop) = action {
                commands.entity(button).insert(LobbyDropButton(drop));
            }
            if matches!(action, ButtonAction::EditLobbySettings | ButtonAction::LobbyDrop(1)) {
                commands.entity(button).insert(LeaderOnly);
            }
        }
    }
    // The flyouts open at the top right of their button once it has
    // widened to OpenButtonWidth 230 (c-240 + 230); rows are 20 tall.
    // CHOOSE CHARACTER (DropDownCoopCharacters.res, 156 x 105): the hero
    // portrait (12, 4) 64 x 64 and the entries at x 80, 70 wide.
    let flyout = flyout_panel(commands, panel, Node { display: Display::None, ..r(-10., 226., 156., 105.) }, 22.5);
    commands.entity(flyout).insert((LobbyDrop(0), GlobalZIndex(120)));
    let mut heroes = std::collections::HashMap::new();
    for key in ["select_random", "select_bill", "select_zoey", "select_louis", "select_francis"]
        .into_iter()
        .map(String::from)
        .chain(["gambler", "producer", "coach", "mechanic"].into_iter().map(|c| format!("s_panel_lobby_{c}")))
    {
        let handle = image(assets, images, &format!("materials/vgui/{key}.vtf"));
        heroes.insert(key, handle);
    }
    let random = heroes.get("select_random").cloned().unwrap_or_default();
    commands.spawn((ImageNode::new(random), rect(18., 6., 96., 96.), LobbyHero(heroes), ChildOf(flyout)));
    for row in 0..5u8 {
        flyout_row(commands, flyout, font, 0, row, row_rect(120., row, 105.), ButtonAction::LobbyCharacter(row));
    }
    // PERMISSIONS (DropDownLobbyGameAccess.res, PC: 146 x 45).
    let flyout = flyout_panel(commands, panel, Node { display: Display::None, ..r(-10., 266., 146., 45.) }, 22.5);
    commands.entity(flyout).insert((LobbyDrop(1), GlobalZIndex(120)));
    for (row, access) in Access::FLYOUT.into_iter().enumerate() {
        hybrid_button(
            commands,
            flyout,
            access.label(),
            font,
            row_rect(12., row as u8, 200.),
            ButtonAction::LobbyAccess(row as u8),
            Hybrid::Flyout,
        );
    }
    // A player's name (DropDownLobbySteamPlayer.res 150 x 65; the leader's
    // DropDownLobbySteamPlayerLeader.res 150 x 85 adds Kick Player). Mute
    // Player is disabled (there is no voice chat). Placed by `presentation`
    // under the row's name.
    let flyout = flyout_panel(commands, panel, Node { display: Display::None, ..r(ROW_X + 91., ROW_Y + 27., 150., 85.) }, 22.5);
    commands.entity(flyout).insert((LobbyDrop(PLAYER_DROP), LobbyPlayerFlyout, GlobalZIndex(120)));
    for (row, label) in ["Send Message", "View Steam ID"].into_iter().enumerate() {
        hybrid_button(
            commands,
            flyout,
            label,
            font,
            row_rect(12., row as u8, 200.),
            ButtonAction::LobbyPlayerCmd(row as u8),
            Hybrid::Flyout,
        );
    }
    disabled_label(commands, flyout, "Mute Player", font, row_rect(12., 2, 200.));
    flyout_row(commands, flyout, font, PLAYER_DROP, 3, row_rect(12., 3, 200.), ButtonAction::LobbyPlayerCmd(3));
    // Player slots (SurvivorListItem.res): ImgReady (2, 8), the voice status
    // (20, 10), ImgPlayerPortrait (40, 0) 28 x 28, PnlGamerPic (72, 11)
    // 16 x 16, and the name drop-down (91, 12) with its ">" indicator.
    let voice = image(assets, images, "materials/vgui/icon_button_voice.vtf");
    let ready = image(assets, images, "materials/vgui/icon_ready_no.vtf");
    for slot in 0..SLOTS {
        let y = ROW_Y + slot as f32 * ROW_STEP;
        // ImgReady: icon_ready_no, players only (nobody readies in a
        // campaign lobby).
        commands.spawn((ImageNode::new(ready.clone()), r(ROW_X + 2., y + 8., 12., 12.), LobbySlotPart(slot), ChildOf(panel)));
        // The voice status, drawn 100 grey.
        commands.spawn((
            ImageNode::new(voice.clone()).with_color(EMPTY_GREY),
            r(ROW_X + 18., y + 6., 14., 14.),
            LobbySlotPart(slot),
            ChildOf(panel),
        ));
        // The portrait and the avatar (centred on the row) in their boxes.
        for (avatar, node) in [(false, r(ROW_X + 40., y, 28., 28.)), (true, r(ROW_X + 72., y + 6., 16., 16.))] {
            let frame = commands
                .spawn((
                    Node { border: UiRect::all(px(BOX_LINE)), ..node },
                    BorderColor::all(BOX_GREY),
                    BackgroundColor(Color::NONE),
                    LobbySlotBox { slot, avatar },
                    ChildOf(panel),
                ))
                .id();
            commands.spawn((
                ImageNode { color: Color::NONE, ..default() },
                Node { width: percent(100.), height: percent(100.), ..default() },
                LobbySlotPicture { slot, avatar },
                ChildOf(frame),
            ));
        }
        // LblEmptySlotAd, drawn DefaultBold at 100 grey.
        commands.spawn((
            Text::new("Player Slot Available"),
            small(font, 21.7),
            TextColor(EMPTY_GREY),
            TextLayout::linebreak(bevy::text::LineBreak::NoWrap),
            r(ROW_X + 91., y + 4., 180., 18.),
            LobbySlotAd(slot),
            ChildOf(panel),
        ));
        commands.spawn((
            Text::new(""),
            small(font, 19.),
            TextColor(SLOT_GREY),
            TextLayout::linebreak(bevy::text::LineBreak::NoWrap),
            r(ROW_X + 91., y + 5., 180., 15.),
            LobbySlot(slot),
            // The name is the player drop-down (DrpPlayer): it opens the
            // player flyout. Hybrid only keeps the plain buttons' red hover
            // fill off it.
            Button,
            BackgroundColor(Color::NONE),
            Action(ButtonAction::LobbyPlayer(slot as u8)),
            Hybrid::Flyout,
            ChildOf(panel),
        ));
    }
    // Lobby chat. ChatBackground c-240/326 261 x 70; LobbyChatHistory
    // c-240/327 260 x 57 (black RichText, ChatFont, south-west, chatscheme
    // 12-wide scroll bar); ChatInputLine c-240/385 260 x 10 (0 0 0 200)
    // with the "Say:" prompt. Retail draws a grey 1-pixel outline round the
    // whole box and a divider above the input line.
    commands.spawn((
        Node { border: UiRect::all(line_px(1.)), ..r(-240., 326., 261., 70.) },
        BackgroundColor(Color::BLACK),
        BorderColor::all(CHAT_LINE),
        ChildOf(panel),
    ));
    let history = commands
        .spawn((
            Node {
                overflow: Overflow::clip(),
                flex_direction: FlexDirection::Column,
                justify_content: JustifyContent::FlexEnd,
                padding: UiRect::left(line_px(4.)),
                ..r(-240., 327., 247., 57.)
            },
            ChildOf(panel),
        ))
        .id();
    for line in 0..CHAT_LINES {
        commands.spawn((
            Text::new(""),
            TextFont {
                font: bevy::text::FontSource::Handle(chat_font.clone()),
                font_size: FontSize::Vh(13. / 7.2),
                ..default()
            },
            TextColor(Color::srgb_u8(216, 216, 216)),
            TextLayout::linebreak(bevy::text::LineBreak::NoWrap),
            TextShadow { offset: Vec2::splat(1.), color: Color::BLACK },
            LobbyChatLine(line),
            ChildOf(history),
        ));
    }
    scroll_button(commands, panel, r(8., 327., 12., 12.), true);
    scroll_button(commands, panel, r(8., 372., 12., 12.), false);
    commands.spawn((
        Node { border: UiRect::top(line_px(1.)), ..r(-240., 384., 261., 11.) },
        BackgroundColor(Color::srgba(0., 0., 0., 200. / 255.)),
        BorderColor::all(CHAT_LINE),
        ChildOf(panel),
    ));
    commands.spawn((
        Text::new("Say:"),
        TextFont {
            font: bevy::text::FontSource::Handle(chat_font.clone()),
            font_size: FontSize::Vh(10. / 7.2),
            ..default()
        },
        TextColor(Color::WHITE),
        TextLayout::linebreak(bevy::text::LineBreak::NoWrap),
        r(-239., 386.5, 258., 9.),
        LobbyChatInput,
        // Touch screens: tapping the line brings up the keyboard.
        Button,
        ChildOf(panel),
    ));
    // Voice chat (BtnVoiceButton): no voice yet, shown disabled.
    commands.spawn((ImageNode::new(voice), r(-255., 401., 15., 15.), ChildOf(panel)));
    disabled_label(commands, panel, "START VOICE CHAT", font, r(-240., 401., 180., 15.));
    // Touch screens: the line being typed, above the on-screen keyboard.
    let bar = commands
        .spawn((
            Node {
                display: Display::None,
                align_items: AlignItems::Center,
                padding: UiRect::horizontal(line_px(10.)),
                border: UiRect::all(line_px(1.)),
                ..rect(240., 24., 800., 44.)
            },
            BackgroundColor(Color::srgba(0., 0., 0., 0.85)),
            BorderColor::all(CHAT_LINE),
            GlobalZIndex(130),
            LobbyTypingBar,
            ChildOf(panel),
        ))
        .id();
    commands.spawn((
        Text::new("Say: _"),
        TextFont {
            font: bevy::text::FontSource::Handle(chat_font.clone()),
            font_size: FontSize::Vh(20. / 7.2),
            ..default()
        },
        TextColor(Color::WHITE),
        TextLayout::linebreak(bevy::text::LineBreak::NoWrap),
        LobbyTypingText,
        ChildOf(bar),
    ));
}

#[derive(Component)]
pub(crate) struct LobbyStartButton;
/// The player flyout (moved under the chosen row).
#[derive(Component)]
pub(crate) struct LobbyPlayerFlyout;
/// BtnStartGame's PC colour.
const START_RED: Color = Color::srgb(1., 12. / 255., 12. / 255.);

/// Flyout entry `row` (20 retail lines = 30 pixels apart), its label set
/// like the other flyouts' (FLYOUT_TEXT below the top, centred in the row).
fn row_rect(x: f32, row: u8, w: f32) -> Node {
    rect(x, FLYOUT_TEXT + (LOBBY_ROW - FLYOUT_ROW) * 0.5 + row as f32 * LOBBY_ROW, w, LOBBY_ROW)
}
const LOBBY_ROW: f32 = 30.;

/// A flyout entry that can be disabled: the hybrid button and a disabled
/// copy in the same place, one shown at a time (`presentation`). The label
/// is filled in by `presentation` too.
fn flyout_row(
    commands: &mut Commands,
    flyout: Entity,
    font: &Handle<Font>,
    drop: u8,
    row: u8,
    node: Node,
    action: ButtonAction,
) {
    let on = hybrid_button(commands, flyout, "", font, node.clone(), action, Hybrid::Flyout);
    commands.entity(on).insert(LobbyFlyoutRow(drop, row, true));
    let off = disabled_label(commands, flyout, "", font, node);
    commands.entity(off).insert(LobbyFlyoutRow(drop, row, false));
}

/// Posts "Name joined." when the lobby is created (L4D360UI_Lobby_Player_Joined).
pub(super) fn open(lobby: &mut Lobby, now: f64) {
    lobby.open = None;
    if !lobby.joined {
        lobby.joined = true;
        lobby.created = true;
        lobby.chat.push(ChatLine {
            prefix: String::new(),
            name: String::new(),
            text: format!("{} joined.", crate::game_chat::local_name()),
            team: Team::Survivor,
            notice: true,
            at: now,
        });
        // Phones have no console: joining a friend goes through this line.
        if crate::game::ui_fit::touch_build() {
            lobby.chat.push(ChatLine {
                prefix: String::new(),
                name: String::new(),
                text: "Join a friend: tap Say:, type connect <IP>".into(),
                team: Team::Survivor,
                notice: true,
                at: now,
            });
        }
    }
}

/// Leaving the lobby empties it (L4D360UI_Lobby_LeaveLobby_Tip: back to the
/// main menu).
pub(super) fn leave(lobby: &mut Lobby) {
    *lobby = Lobby { access: lobby.access, left: true, ..default() };
}

/// Empties the lobby without a "left" signal (the session already ended).
pub(crate) fn leave_quiet(lobby: &mut Lobby) {
    *lobby = Lobby { access: lobby.access, ..default() };
}

/// The game starts from the lobby: the lobby screen closes, but an online
/// session stays up (chat keeps working in game).
pub(super) fn start(lobby: &mut Lobby) {
    let was_leader = lobby.joined && !lobby.client;
    *lobby = Lobby { access: lobby.access, started: was_leader, ..default() };
}

/// Touch screens: tapping the lobby's "Say:" line brings up the keyboard.
pub(crate) fn chat_tap(taps: Query<&Interaction, (Changed<Interaction>, With<LobbyChatInput>)>) {
    if taps.iter().any(|i| *i == Interaction::Pressed) {
        crate::game_chat::lobby_keyboard(true);
    }
}

/// Lobby chat typing while the lobby is shown: Enter posts "Name :  text".
pub(crate) fn chat_keys(
    frontend: Res<Frontend>,
    mut lobby: ResMut<Lobby>,
    mut events: MessageReader<KeyboardInput>,
    mut ime: MessageReader<bevy::window::Ime>,
    time: Res<Time<Real>>,
) {
    if frontend.page != Page::Lobby {
        events.clear();
        ime.clear();
        return;
    }
    // `--capture-lobby`: a lobby with its joined notice and a chat line.
    if !lobby.joined && std::env::args().any(|a| a == "--capture-lobby") {
        let now = time.elapsed_secs_f64();
        open(&mut lobby, now);
        // `--capture-lobby-members`: a chosen survivor, a Random and an open slot.
        if std::env::args().any(|a| a == "--capture-lobby-members") {
            lobby.members = [("Chosen", "Coach"), ("Random", "Nick"), ("Other", "Rochelle")].map(|(n, s)| (n.into(), s.into(), 0)).into();
            lobby.member_ids = vec![0, 1, 2];
            lobby.member_random = vec![false, true, false];
        }
        let me = crate::game_chat::local_name();
        lobby.chat.push(crate::game_chat::compose(crate::game_chat::Mode::All, Team::Survivor, false, &me, "ready when you are", now));
    }
    let mut send = false;
    for key in events.read() {
        if crate::game_chat::edit(&mut lobby.input, key) == Some(true) {
            send = true;
        }
    }
    for event in ime.read() {
        if let bevy::window::Ime::Commit { value, .. } = event {
            lobby.input.push_str(value);
        }
    }
    if send {
        let text = std::mem::take(&mut lobby.input).trim().to_string();
        // Phones have no console: "connect <address>" (and "disconnect",
        // "status") typed here run as console commands.
        let verb = text.trim_start_matches('/').split_whitespace().next().unwrap_or("").to_ascii_lowercase();
        if matches!(verb.as_str(), "connect" | "disconnect" | "status" | "connect_lobby") {
            let reply = crate::multiplayer::command(text.trim_start_matches('/')).unwrap_or_default();
            if !reply.is_empty() {
                lobby.chat.push(ChatLine {
                    prefix: String::new(),
                    name: String::new(),
                    text: reply,
                    team: Team::Survivor,
                    notice: true,
                    at: time.elapsed_secs_f64(),
                });
            }
        } else if !text.is_empty() {
            lobby.outgoing.push(text.clone());
            let line = crate::game_chat::compose(
                crate::game_chat::Mode::All,
                Team::Survivor,
                false,
                &crate::game_chat::local_name(),
                &text,
                time.elapsed_secs_f64(),
            );
            lobby.chat.push(line);
        }
        // Phones: Return sends and puts the keyboard away.
        crate::game_chat::lobby_keyboard(false);
    }
}

/// Touch screens: the on-screen keyboard covers the lobby's "Say:" line, so
/// while it is up the line being typed shows in a bar at the top.
#[derive(Component)]
pub(crate) struct LobbyTypingBar;
#[derive(Component)]
pub(crate) struct LobbyTypingText;
pub(crate) fn typing_bar(
    frontend: Res<Frontend>,
    lobby: Res<Lobby>,
    mut bar: Query<&mut Node, With<LobbyTypingBar>>,
    mut text: Query<&mut Text, With<LobbyTypingText>>,
) {
    // `--capture-lobby-typing`: shown as if the keyboard were up.
    let forced = std::env::args().any(|a| a == "--capture-lobby-typing");
    let show = frontend.page == Page::Lobby
        && crate::game::ui_fit::touch_build()
        && (crate::game_chat::lobby_keyboard_up() || forced);
    for mut node in &mut bar {
        let display = if show { Display::Flex } else { Display::None };
        if node.display != display {
            node.display = display;
        }
    }
    if show {
        let value = format!("Say: {}_", lobby.input);
        for mut t in &mut text {
            if t.0 != value {
                t.0 = value.clone();
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn presentation(
    frontend: Res<Frontend>,
    lobby: Res<Lobby>,
    sel: Res<crate::campaign_settings::Selection>,
    catalog: Res<crate::campaign_settings::Catalog>,
    art: Res<MenuArt>,
    mut texts: Query<(
        &mut Text,
        Option<&LobbyText>,
        Option<&LobbySlot>,
        Option<&LobbyChatLine>,
        Option<&LobbyChatInput>,
    )>,
    mut poster: Query<&mut ImageNode, With<LobbyPoster>>,
    mut parts: Query<(&LobbySlotPart, &mut Node), Without<LobbyDrop>>,
    start: Query<&Children, With<LobbyStartButton>>,
    mut colors: Query<&mut TextColor, Without<Glow>>,
) {
    if frontend.page != Page::Lobby {
        return;
    }
    let c = &catalog.campaigns[sel.campaign];
    let ch = &c.chapters[sel.chapter];
    let me = crate::game_chat::local_name();
    let mode = LobbyMode::from_menu(frontend.mode);
    let xbox = crate::xbox_link::in_xbox_lobby();
    // L4D360UI_Access_LAN on a System Link game; the server line is
    // L4D360UI_Lobby_ServerType_Listen (we always host the game).
    let summary = summary_lines(
        mode,
        if xbox { "System Link Game" } else { lobby.access.label() },
        sel.difficulty,
        &c.name,
        &ch.name,
        if xbox { "" } else { "Hosting Local Server" },
    );
    let leader = if lobby.leader.is_empty() { me.clone() } else { lobby.leader.clone() };
    let shown: Vec<&ChatLine> = lobby.chat.lines.iter().rev().take(CHAT_LINES).collect();
    for (mut text, field, slot, chat, input) in &mut texts {
        let value = if let Some(field) = field {
            match field.0 {
                TITLE => mode.title().to_string(),
                LEADER => format!("Lobby Leader: {leader}"),
                n => summary.get((n - SUMMARY) as usize).cloned().unwrap_or_default(),
            }
        } else if let Some(slot) = slot {
            // The name with the drop-down's ">" (ShowDropDownIndicator).
            if !lobby.members.is_empty() {
                match lobby.members.get(slot.0) {
                    Some((name, _, _)) => format!("{name} >"),
                    None => String::new(),
                }
            } else if slot.0 == 0 {
                format!("{me} >")
            } else {
                String::new()
            }
        } else if let Some(chat) = chat {
            // Newest line at the bottom.
            shown.get(CHAT_LINES - 1 - chat.0).map(|l| l.plain()).unwrap_or_default()
        } else if input.is_some() {
            format!("Say: {}_", lobby.input)
        } else {
            continue;
        };
        if text.0 != value {
            text.0 = value;
        }
    }
    if let Some(handle) = art.chapters.get(&ch.image) {
        for mut image in &mut poster {
            if image.image != *handle {
                image.image = handle.clone();
            }
        }
    }
    let filled = player_count(&lobby);
    for (part, mut node) in &mut parts {
        let display = if part.0 < filled { Display::Flex } else { Display::None };
        if node.display != display {
            node.display = display;
        }
    }
    // START THE GAME: red for the leader, the disabled grey for a guest
    // (L4D360UI_Lobby_StartMatchmacking_Disabled_Tip).
    let start_colour = if lobby.client { DISABLED_GREY } else { START_RED };
    for children in &start {
        for child in children {
            if let Ok(mut colour) = colors.get_mut(*child) {
                if colour.0 != start_colour {
                    colour.0 = start_colour;
                }
            }
        }
    }
}

/// Disabled button text (88 97 104 at alpha 64, as `disabled_label`).
const DISABLED_GREY: Color = Color::srgba(88. / 255., 97. / 255., 104. / 255., 64. / 255.);

/// The lobby flyouts: which one shows (and where the player flyout goes),
/// the drop-down buttons' open width, each entry's label and whether it is
/// enabled, and the hero portrait.
#[allow(clippy::too_many_arguments)]
pub(crate) fn flyouts(
    frontend: Res<Frontend>,
    lobby: Res<Lobby>,
    sel: Res<crate::campaign_settings::Selection>,
    catalog: Res<crate::campaign_settings::Catalog>,
    mut panels: Query<(&LobbyDrop, &mut Node, Has<LobbyPlayerFlyout>), Without<LobbyFlyoutRow>>,
    mut buttons: Query<(&LobbyDropButton, &mut Node), (Without<LobbyDrop>, Without<LobbyFlyoutRow>)>,
    mut rows: Query<(&LobbyFlyoutRow, &mut Node, Option<&Interaction>, &Children), Without<LobbyDrop>>,
    mut labels: Query<&mut Text>,
    mut hero: Query<(&LobbyHero, &mut ImageNode)>,
) {
    use crate::campaign_settings::Survivor;
    if frontend.page != Page::Lobby {
        return;
    }
    for (drop, mut node, player) in &mut panels {
        let display = if lobby.open == Some(drop.0) { Display::Flex } else { Display::None };
        if node.display != display {
            node.display = display;
        }
        if player {
            // Under the chosen row's name.
            let top = vh(1.5 * (ROW_Y + lobby.player_slot as f32 * ROW_STEP + 27. + FRAME_Y) / 7.2);
            if node.top != top {
                node.top = top;
            }
            // The leader's flyout is one entry (20 lines) taller.
            let kick = player_options(&lobby, lobby.player_slot).is_some_and(|(_, kick)| kick);
            let tall = vh(1.5 * if kick { 85. } else { 65. } / 7.2);
            if node.height != tall {
                node.height = tall;
            }
        }
    }
    for (button, mut node) in &mut buttons {
        // OpenButtonWidth 230 while open, 180 otherwise.
        let width = vh(1.5 * if lobby.open == Some(button.0) { 230. } else { 180. } / 7.2);
        if node.width != width {
            node.width = width;
        }
    }
    let original = catalog.campaigns.get(sel.campaign).is_some_and(|c| c.original);
    let characters = character_rows(original);
    let taken = taken(&lobby);
    let kick = player_options(&lobby, lobby.player_slot).is_some_and(|(_, kick)| kick);
    let mut hovered: Option<Option<Survivor>> = None;
    for (row, mut node, interaction, children) in &mut rows {
        let (label, enabled, shown) = match row.0 {
            0 if row.1 == RANDOM_ROW => ("Random".to_string(), taken.len() < 4, true),
            0 => {
                let s = characters[row.1 as usize];
                (s.name().to_string(), !taken.contains(&s.name().to_ascii_lowercase()), true)
            }
            // Kick Player: the leader's flyout only.
            _ => ("Kick Player".to_string(), true, kick),
        };
        let display = if shown && enabled == row.2 { Display::Flex } else { Display::None };
        if node.display != display {
            node.display = display;
        }
        if row.0 == 0 && row.2 && matches!(interaction, Some(Interaction::Hovered | Interaction::Pressed)) {
            hovered = Some((row.1 != RANDOM_ROW).then(|| characters[row.1 as usize]));
        }
        // The disabled copy keeps its label one level down.
        for child in children {
            if let Ok(mut text) = labels.get_mut(*child) {
                if text.0 != label {
                    text.0 = label.clone();
                }
            }
        }
    }
    // The portrait follows the entry under the pointer, else our choice.
    let key = hero_key(hovered.unwrap_or(lobby.chosen.then_some(sel.survivor)));
    for (pictures, mut image) in &mut hero {
        if let Some(handle) = pictures.0.get(&key) {
            if image.image != *handle {
                image.image = handle.clone();
            }
        }
    }
}

/// Steam avatars already turned into images, and when missing ones were
/// last asked for.
#[derive(Default)]
pub(crate) struct AvatarCache {
    images: std::collections::HashMap<u64, Handle<Image>>,
    /// Lobby portraits by name (`hero_key`).
    portraits: std::collections::HashMap<String, Handle<Image>>,
    last_try: Option<std::time::Instant>,
}

/// The player rows' portraits and Steam avatars (retail ImgPlayerPortrait
/// and PnlGamerPic), their boxes and the open slots' text.
/// Steam may still be downloading an avatar; missing ones are retried about
/// once a second. Without Steam or an avatar the empty box stays.
#[allow(clippy::too_many_arguments)]
pub(crate) fn avatars(
    frontend: Res<Frontend>,
    lobby: Res<Lobby>,
    sel: Res<crate::campaign_settings::Selection>,
    source: Option<Res<crate::game_ui::HudSource>>,
    time: Res<Time<Real>>,
    names: Query<(&LobbySlot, &Interaction)>,
    mut slots: Query<(&LobbySlotPicture, &mut ImageNode), Without<LobbyPoster>>,
    mut boxes: Query<(&LobbySlotBox, &mut BackgroundColor)>,
    mut ads: Query<(&LobbySlotAd, &mut Node)>,
    mut images: ResMut<Assets<Image>>,
    mut cache: Local<AvatarCache>,
) {
    use bevy::asset::RenderAssetUsages;
    use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
    if frontend.page != Page::Lobby {
        return;
    }
    // Offline the lobby holds just us.
    let ids: Vec<u64> = if lobby.members.is_empty() {
        vec![crate::steam::me().unwrap_or(0)]
    } else {
        lobby.members.iter().map(|m| m.2).collect()
    };
    let missing = ids.iter().any(|&id| id != 0 && !cache.images.contains_key(&id));
    let due = cache.last_try.is_none_or(|t| t.elapsed().as_secs_f32() >= 1.);
    if missing && due {
        cache.last_try = Some(std::time::Instant::now());
        for &id in &ids {
            if id == 0 || cache.images.contains_key(&id) {
                continue;
            }
            let Some((w, h, rgba)) = crate::steam::avatar(id) else { continue };
            if rgba.len() != (w * h * 4) as usize {
                continue;
            }
            let image = Image::new(
                Extent3d { width: w, height: h, depth_or_array_layers: 1 },
                TextureDimension::D2,
                rgba,
                TextureFormat::Rgba8UnormSrgb,
                RenderAssetUsages::default(),
            );
            cache.images.insert(id, images.add(image));
        }
    }
    // Portraits (the avatar table, gameui 101f79f0): the lobby art.
    let players = player_count(&lobby);
    let keys: Vec<String> = (0..players).map(|slot| hero_key(shown_survivor(&lobby, sel.survivor, slot))).collect();
    for key in &keys {
        if !cache.portraits.contains_key(key) {
            if let Some(mut assets) = source.as_ref().and_then(|s| SourceAssets::new(&s.0, vec![]).ok()) {
                let handle = super::image(&mut assets, &mut images, &format!("materials/vgui/{key}.vtf"));
                cache.portraits.insert(key.clone(), handle);
            }
        }
    }
    let picture = |slot: usize, avatar: bool| -> Option<&Handle<Image>> {
        if avatar {
            ids.get(slot).and_then(|id| cache.images.get(id))
        } else {
            keys.get(slot).and_then(|key| cache.portraits.get(key))
        }
    };
    // CPlayerItem::Paint (gameui 1004be70): a box with no picture is a
    // hollow 2-pixel outline; with one it is filled and the picture drawn 2
    // pixels inside it at 200, or pulsing 200 + 55 sin 4t under focus.
    let pulse = 200. + 55. * (time.elapsed_secs() * 4.).sin();
    for (part, mut node) in &mut slots {
        let shade = if names.iter().any(|(n, i)| n.0 == part.slot && *i != Interaction::None) { pulse } else { 200. };
        let color = match picture(part.slot, part.avatar) {
            Some(handle) => {
                if node.image != *handle {
                    node.image = handle.clone();
                }
                Color::srgb(shade / 255., shade / 255., shade / 255.)
            }
            None => Color::NONE,
        };
        if node.color != color {
            node.color = color;
        }
    }
    for (frame, mut fill) in &mut boxes {
        let color = if picture(frame.slot, frame.avatar).is_some() { BOX_GREY } else { Color::NONE };
        if fill.0 != color {
            fill.0 = color;
        }
    }
    for (ad, mut node) in &mut ads {
        let display = if ad.0 < players { Display::None } else { Display::Flex };
        if node.display != display {
            node.display = display;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn opening_the_lobby_posts_one_joined_notice_and_leaving_resets_it() {
        let mut lobby = Lobby::default();
        open(&mut lobby, 1.);
        open(&mut lobby, 2.);
        assert_eq!(lobby.chat.lines.len(), 1);
        assert!(lobby.chat.lines[0].text.ends_with(" joined."));
        lobby.access = Access::Friends;
        lobby.input = "hi".into();
        leave(&mut lobby);
        assert!(lobby.chat.lines.is_empty() && lobby.input.is_empty() && !lobby.joined && lobby.left);
        assert_eq!(lobby.access, Access::Friends, "the access choice is kept");
    }

    #[test]
    fn summary_lines_follow_the_mode() {
        use crate::campaign_settings::Difficulty::Advanced;
        let lines = |mode| summary_lines(mode, "Public Game", Advanced, "Dead Center", "1: Hotel", "Hosting Local Server");
        assert_eq!(
            lines(LobbyMode::Coop),
            ["Public Game", "Campaign - Advanced", "Dead Center", "1: Hotel", "Hosting Local Server"].map(String::from)
        );
        assert_eq!(lines(LobbyMode::Realism)[1], "Realism - Advanced");
        assert_eq!(
            lines(LobbyMode::Survival),
            ["Public Game", "Survival", "1: Hotel", "Hosting Local Server", ""].map(String::from)
        );
        assert_eq!(
            lines(LobbyMode::Versus),
            ["Public Game", "Dead Center", "1: Hotel", "Hosting Local Server", ""].map(String::from)
        );
        assert_eq!(LobbyMode::from_menu(0).title(), "CAMPAIGN LOBBY");
        assert_eq!(LobbyMode::from_menu(2).title(), "REALISM LOBBY");
        assert_eq!(LobbyMode::from_menu(crate::survival::MODE_INDEX).title(), "SURVIVAL LOBBY");
    }

    #[test]
    fn permissions_offer_friends_and_public_and_post_the_change() {
        assert_eq!(Access::FLYOUT, [Access::Friends, Access::Public]);
        let mut lobby = Lobby::default();
        set_access(&mut lobby, Access::Public, 1.);
        assert!(lobby.chat.lines.is_empty(), "no change, no notice");
        set_access(&mut lobby, Access::Friends, 2.);
        assert_eq!(lobby.access, Access::Friends);
        assert_eq!(lobby.chat.lines.back().unwrap().text, "Game is now friends-only.");
    }

    #[test]
    fn characters_come_in_retail_order_and_taken_ones_are_refused() {
        use crate::campaign_settings::Survivor;
        assert_eq!(character_rows(false), [Survivor::Nick, Survivor::Rochelle, Survivor::Coach, Survivor::Ellis]);
        assert_eq!(character_rows(true), [Survivor::Bill, Survivor::Zoey, Survivor::Louis, Survivor::Francis]);
        let mut lobby = Lobby::default();
        assert_eq!(pick_character(&lobby, false, 1, 0), Some(Survivor::Rochelle));
        // Online: we are id 1; the leader (0) plays Nick, another Coach.
        lobby.members = vec![
            ("Host".into(), "Nick".into(), 0),
            ("Me".into(), "Ellis".into(), 0),
            ("Third".into(), "Coach".into(), 0),
        ];
        lobby.member_ids = vec![0, 1, 2];
        lobby.my_id = 1;
        assert_eq!(pick_character(&lobby, false, 0, 0), None, "Nick is taken");
        assert_eq!(pick_character(&lobby, false, 3, 0), Some(Survivor::Ellis), "our own is free");
        for seed in 0..8 {
            let s = pick_character(&lobby, false, RANDOM_ROW, seed).unwrap();
            assert!(matches!(s, Survivor::Rochelle | Survivor::Ellis), "{s:?}");
        }
        assert_eq!(hero_key(None), "select_random");
        assert_eq!(hero_key(Some(Survivor::Coach)), "s_panel_lobby_coach");
        assert_eq!(hero_key(Some(Survivor::Zoey)), "select_zoey");
    }

    #[test]
    fn random_players_show_a_question_mark_and_hold_nobody() {
        use crate::campaign_settings::Survivor;
        let mut lobby = Lobby { joined: true, ..default() };
        assert_eq!(hero_key(shown_survivor(&lobby, Survivor::Ellis, 0)), "select_random", "nobody chosen yet");
        assert!(roll(&mut lobby, false, 1).is_some());
        assert!(roll(&mut lobby, false, 2).is_none(), "once");
        assert!(roll(&mut lobby, true, 2).is_some(), "again for the other cast");
        lobby.chosen = true;
        assert_eq!(hero_key(shown_survivor(&lobby, Survivor::Ellis, 0)), "s_panel_lobby_mechanic");
        assert!(roll(&mut lobby, false, 3).is_none());
        lobby.members = vec![("Host".into(), "Nick".into(), 0), ("Me".into(), "Ellis".into(), 0)];
        lobby.member_ids = vec![0, 1];
        lobby.my_id = 1;
        lobby.member_random = vec![true, false];
        assert_eq!(shown_survivor(&lobby, Survivor::Ellis, 0), None);
        assert_eq!(shown_survivor(&lobby, Survivor::Ellis, 1), Some(Survivor::Ellis));
        assert_eq!(pick_character(&lobby, false, 0, 0), Some(Survivor::Nick), "a Random player does not hold Nick");
    }

    #[test]
    fn only_the_leader_kicks_and_never_themselves() {
        let mut lobby = Lobby::default();
        lobby.members = vec![("Host".into(), "Nick".into(), 7), ("Guest".into(), "Ellis".into(), 9)];
        lobby.member_ids = vec![0, 1];
        lobby.my_id = 0;
        assert_eq!(player_options(&lobby, 0), Some((7, false)));
        assert_eq!(player_options(&lobby, 1), Some((9, true)));
        assert_eq!(player_options(&lobby, 2), None, "open slots have no flyout");
        lobby.client = true;
        lobby.my_id = 1;
        assert_eq!(player_options(&lobby, 0), Some((7, false)), "a guest cannot kick");
    }
}
