//! Hold-Tab player board, laid out in the native 480-line PC VGUI space.
//! Local character portraits replace Steam avatars; networking is not simulated.
use crate::{
    campaign_settings::{Catalog, SessionSettings, Survivor},
    game_state::{Match, Squad},
    source_assets::SourceAssets,
    special_infected::SpecialClass,
};
use bevy::prelude::*;
use std::collections::HashMap;

#[derive(Component)]
struct Board;
#[derive(Component)]
struct SurvivorRow(usize);
#[derive(Component)]
struct InfectedRow(usize);
#[derive(Component)]
struct Fill(usize);
#[derive(Component)]
struct Item {
    row: usize,
    slot: usize,
}
#[derive(Component)]
enum Caption {
    Name(usize),
    Status(usize),
    InfectedName(usize),
    Score(usize),
    VersusScore(usize),
    VersusChapter,
}
#[derive(Component)]
struct VersusPanel;
#[derive(Component)]
struct VersusDistance(usize);
#[derive(Component)]
struct TeamMenu;
#[derive(Component)]
struct TeamChoice(u8);
#[derive(Component)]
struct TeamStatus;
static TEAM_MENU_OPEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub(crate) fn team_menu_open() -> bool {
    TEAM_MENU_OPEN.load(std::sync::atomic::Ordering::Relaxed)
}
fn setup_team_menu(commands: &mut Commands, font: &Handle<Font>, cards: [Handle<Image>; 2]) {
    let root = commands.spawn((Node {
        position_type: PositionType::Absolute,
        width: percent(100.), height: percent(100.),
        justify_content: JustifyContent::Center, align_items: AlignItems::Center,
        display: Display::None, ..default()
    }, GlobalZIndex(220), TeamMenu)).id();
    // PC TeamMenu.res: black 390x180 panel with two 95 square team pictures.
    let panel = commands.spawn((Node {
        width: vh(390. / 4.8), height: vh(180. / 4.8),
        margin: UiRect::top(vh(24.)), border: UiRect::all(px(1.)), ..default()
    }, BackgroundColor(Color::srgba(0., 0., 0., 0.90)),
        BorderColor::all(Color::srgb_u8(86, 46, 38)), ChildOf(root))).id();
    text(commands, panel, font, "SELECT A SIDE TO JOIN", rect(13., 11., 280., 24.), 16.);
    for (id, x, image) in [(0, 65., cards[0].clone()), (1, 200., cards[1].clone())] {
        let button = commands.spawn((Button, TeamChoice(id),
            Node { border: UiRect::all(px(1.)), ..rect(x, 40., 95., 95.) },
            BorderColor::all(Color::WHITE), BackgroundColor(Color::BLACK), ImageNode::new(image),
            ChildOf(panel))).id();
        commands.entity(button).insert(Name::new(if id == 0 { "Play Survivors" } else { "Play Infected" }));
    }
    let cancel = commands.spawn((Button, TeamChoice(2), rect(300., 148., 80., 18.),
        BackgroundColor(Color::srgb_u8(47, 47, 47)), ChildOf(panel))).id();
    text(commands, cancel, font, "CANCEL", rect(20., 2., 60., 14.), 11.);
    let status = text(commands, panel, font, "", rect(13., 148., 275., 25.), 11.);
    commands.entity(status).insert(TeamStatus);
}
fn team_menu(
    keys: Res<ButtonInput<KeyCode>>, frontend: Res<crate::game_menu::Frontend>,
    console: Res<crate::game_console::Console>,
    cinematic: Option<Res<crate::l4d2r_cinematic::MapLogic>>,
    mut roots: Query<&mut Node, With<TeamMenu>>,
    mut buttons: Query<(&Interaction, &TeamChoice, &mut BackgroundColor)>,
    mut status: Query<&mut Text, With<TeamStatus>>,
    mut open: Local<bool>,
) {
    use std::sync::atomic::Ordering::Relaxed;
    let capture = std::env::args().any(|a| a == "--capture-team-menu");
    let enabled = frontend.page == crate::game_menu::Page::Game
        && !console.open && !cinematic.as_ref().is_some_and(|c| c.active)
        && crate::game_modes::current().versus_rules();
    if !enabled || keys.just_pressed(KeyCode::Escape) { *open = false; }
    else if keys.just_pressed(KeyCode::KeyM) { *open = !*open; }
    let can_switch = !crate::net_flow::online();
    let mut selected = if keys.just_pressed(KeyCode::Digit1) { Some(0) }
        else if keys.just_pressed(KeyCode::Digit2) { Some(1) } else { None };
    for (interaction, choice, mut color) in &mut buttons {
        let allowed = choice.0 == 2 || can_switch;
        color.0 = match (allowed, *interaction) {
            (false, _) => Color::srgb_u8(51, 48, 43),
            (true, Interaction::Hovered | Interaction::Pressed) => Color::srgb_u8(173, 66, 32),
            _ => Color::srgb_u8(82, 69, 55),
        };
        if allowed && *interaction == Interaction::Pressed { selected = Some(choice.0); }
    }
    if enabled && *open {
        if let Some(choice) = selected {
            if choice == 2 { *open = false; }
            else if can_switch {
                let cmd = if choice == 0 { "team survivor" } else { "team infected" };
                crate::source_commands::submit(cmd);
                *open = false;
            }
        }
    }
    let showing = enabled && (*open || capture);
    TEAM_MENU_OPEN.store(showing, Relaxed);
    for mut node in &mut roots { node.display = if showing { Display::Flex } else { Display::None }; }
    let message = if !can_switch { "Online team changes are not supported yet." } else { "" };
    for mut label in &mut status { if label.0 != message { label.0 = message.into(); } }
}
#[derive(Resource)]
struct Artwork {
    images: HashMap<String, Handle<Image>>,
}

fn rect(x: f32, y: f32, w: f32, h: f32) -> Node {
    Node {
        position_type: PositionType::Absolute,
        left: vh(x / 4.8),
        top: vh(y / 4.8),
        width: vh(w / 4.8),
        height: vh(h / 4.8),
        ..default()
    }
}
fn text(
    commands: &mut Commands,
    parent: Entity,
    font: &Handle<Font>,
    value: &str,
    node: Node,
    size: f32,
) -> Entity {
    commands
        .spawn((
            node,
            Text::new(value),
            TextFont {
                font: bevy::text::FontSource::Handle(font.clone()),
                font_size: FontSize::Vh(size / 4.8),
                ..default()
            },
            TextColor(Color::WHITE),
            ChildOf(parent),
        ))
        .id()
}
fn art(commands: &mut Commands, parent: Entity, handle: Handle<Image>, node: Node) -> Entity {
    commands
        .spawn((
            node,
            ImageNode::new(handle).with_mode(bevy::ui::widget::NodeImageMode::Stretch),
            ChildOf(parent),
        ))
        .id()
}
fn roster(session: &SessionSettings) -> Vec<Survivor> {
    let order = if session.original {
        Survivor::roster(true)
    } else {
        [
            Survivor::Nick,
            Survivor::Rochelle,
            Survivor::Coach,
            Survivor::Ellis,
        ]
    };
    std::iter::once(session.survivor)
        .chain(order.into_iter().filter(|s| *s != session.survivor))
        .collect()
}
fn health_fraction(state: Option<&Match>) -> f32 {
    state.map_or(0., |s| {
        if s.dead {
            0.
        } else if s.incap {
            (s.incap_health / 300.).clamp(0., 1.)
        } else {
            ((s.health + s.temporary) / 100.).clamp(0., 1.)
        }
    })
}
fn show(held: bool, focused: bool, playing: bool, console: bool, cinematic: bool) -> bool {
    held && focused && playing && !console && !cinematic
}
pub fn install(app: &mut App) {
    app.add_systems(Startup, setup.before(crate::game_ui::target_camera))
        .add_systems(Update, update.after(crate::game_menu::update))
        .add_systems(Update, team_menu.before(crate::game::controls));
}
pub(crate) fn setup(
    mut commands: Commands,
    source: Res<crate::game_ui::HudSource>,
    session: Res<SessionSettings>,
    catalog: Res<Catalog>,
    mut images: ResMut<Assets<Image>>,
    mut fonts: ResMut<Assets<Font>>,
) {
    let Ok(mut assets) = SourceAssets::new(&source.0, vec![]) else {
        return;
    };
    let font = assets
        .read("resource/stubble-bold.vfont")
        .and_then(|b| crate::vfont::decode(&b))
        .map(|b| crate::game_ui::shared_font(&mut *fonts, b))
        .unwrap_or_default();
    let mut handles = HashMap::new();
    for key in [
        "scoreboardbg",
        "hud/healthbar_withglow_white",
        "hud/icon_first_aid_kit",
        "hud/icon_painpills",
        "hud/icon_molotov",
        "hud/icon_pipebomb",
        "hud/icon_boomer_bile",
        "hud/icon_adrenaline",
    ] {
        let path = format!("materials/vgui/{key}.vtf");
        if assets.read(&path).is_ok() {
            handles.insert(
                key.into(),
                crate::game_menu::image(&mut assets, &mut images, &path),
            );
        }
    }
    for s in Survivor::roster(session.original) {
        let key = format!("s_panel_{}", s.character());
        handles.insert(
            key.clone(),
            crate::game_menu::image(
                &mut assets,
                &mut images,
                &format!("materials/vgui/{key}.vtf"),
            ),
        );
    }
    for role in SpecialClass::ALL {
        let path = format!("materials/vgui/hud/zombieteamimage_{}.vtf", role.name());
        if assets.read(&path).is_ok() {
            handles.insert(
                format!("infected_{}", role.name()),
                crate::game_menu::image(&mut assets, &mut images, &path),
            );
        }
    }
    let root = commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                width: percent(100.),
                height: percent(100.),
                display: Display::None,
                ..default()
            },
            GlobalZIndex(200),
            Board,
        ))
        .id();
    let cards = ["select_survivors", "select_pz"].map(|name| {
        crate::game_menu::image(&mut assets, &mut images, &format!("materials/vgui/{name}.vtf"))
    });
    setup_team_menu(&mut commands, &font, cards.clone());
    let panel = commands
        .spawn((
            rect(0., 0., 340., 480.),
            BackgroundColor(Color::srgba(0., 0., 0., 0.90)),
            ChildOf(root),
        ))
        .id();
    if let Some(bg) = handles.get("scoreboardbg") {
        art(&mut commands, panel, bg.clone(), rect(0., 0., 340., 480.));
    }
    let versus_layout = crate::game_modes::current().versus_rules();
    let vs = commands.spawn((
        Node { display: Display::None, ..rect(20., 39., 300., 108.) },
        VersusPanel, ChildOf(panel),
    )).id();
    for (team, x, title) in [(0, 0., "Your Team"), (1, 156., "Enemy Team")] {
        let summary = commands.spawn((rect(x, 0., 144., 38.),
            BackgroundColor(Color::srgba(0., 0., 0., 0.90)), ChildOf(vs))).id();
        text(&mut commands, summary, &font, title, rect(9., 5., 120., 13.), 11.);
        let caption = text(&mut commands, summary, &font, "", rect(9., 20., 130., 15.), 11.);
        commands.entity(caption).insert(Caption::VersusScore(team));
    }
    let chapter_score = commands.spawn((rect(0., 45., 300., 60.),
        BackgroundColor(Color::srgba(0., 0., 0., 0.90)), ChildOf(vs))).id();
    art(&mut commands, chapter_score, cards[0].clone(), rect(6., 5., 48., 48.));
    let chapter = text(&mut commands, chapter_score, &font, "", rect(60., 5., 234., 15.), 11.);
    commands.entity(chapter).insert(Caption::VersusChapter);
    for lane in 0..4 {
        let track = commands.spawn((rect(60., 25. + lane as f32 * 5., 234., 3.),
            BackgroundColor(Color::srgb_u8(58, 57, 57)), ChildOf(chapter_score))).id();
        commands.spawn((rect(0., 0., 0., 3.), VersusDistance(lane),
            BackgroundColor(Color::srgb_u8(209, 172, 106)), ChildOf(track)));
    }
    let campaign = catalog.campaigns.iter().find(|c| {
        c.chapters
            .iter()
            .any(|chapter| chapter.map.file_stem() == session.map.file_stem())
    });
    let title = campaign.map_or_else(
        || {
            session
                .map
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .replace('_', " ")
        },
        |c| c.name.clone(),
    );
    text(
        &mut commands,
        panel,
        &font,
        &format!("{title}, {}", if versus_layout { "Versus Mode" } else { session.difficulty.name() }),
        rect(20., 13., 310., 24.),
        18.,
    );
    if let Some(campaign) = campaign.filter(|_| !versus_layout) {
        let current = campaign
            .chapters
            .iter()
            .position(|c| c.map.file_stem() == session.map.file_stem())
            .unwrap_or(0);
        for (i, chapter) in campaign.chapters.iter().take(5).enumerate() {
            let path = format!(
                "materials/vgui/{}.vtf",
                chapter
                    .image
                    .trim_start_matches("vgui/")
                    .trim_end_matches(".vtf")
            );
            let image = crate::game_menu::image(&mut assets, &mut images, &path);
            let id = art(
                &mut commands,
                panel,
                image.clone(),
                rect(20. + i as f32 * 62., 90., 60., 30.),
            );
            if i < current {
                commands.entity(id).insert(ImageNode {
                    color: Color::srgb(0.4, 0.4, 0.4),
                    ..ImageNode::new(image).with_mode(bevy::ui::widget::NodeImageMode::Stretch)
                });
            }
            let caption = if i == current {
                Some("Now Playing")
            } else if i + 1 == campaign.chapters.len() {
                Some("Rescue")
            } else {
                None
            };
            if let Some(caption) = caption {
                // Bitmap-like arrow avoids a missing Unicode glyph when the
                // installed Stubble font has no triangle character.
                for line in 0..5 {
                    let width = 1. + line as f32 * 2.;
                    commands.spawn((
                        rect(
                            50. + i as f32 * 62. - width / 2.,
                            116. + line as f32,
                            width,
                            1.,
                        ),
                        BackgroundColor(Color::srgb_u8(192, 192, 192)),
                        ChildOf(panel),
                    ));
                }
                let id = text(
                    &mut commands,
                    panel,
                    &font,
                    caption,
                    rect(10. + i as f32 * 62., 120., 80., 13.),
                    10.,
                );
                commands
                    .entity(id)
                    .insert(TextLayout::default().with_justify(Justify::Center));
            }
        }
    }
    for (i, survivor) in roster(&session).into_iter().enumerate() {
        let row = commands
            .spawn((
                rect(20., 160. + i as f32 * 30., 300., 28.),
                BackgroundColor(Color::srgb_u8(129, 114, 89)),
                SurvivorRow(i),
                ChildOf(panel),
            ))
            .id();
        art(
            &mut commands,
            row,
            handles[&format!("s_panel_{}", survivor.character())].clone(),
            rect(2., 2., 24., 24.),
        );
        let id = text(
            &mut commands,
            row,
            &font,
            survivor.name(),
            rect(30., 4., 220., 16.),
            12.,
        );
        commands.entity(id).insert(Caption::Name(i));
        let status = text(
            &mut commands,
            row,
            &font,
            "",
            rect(175., 12., 75., 14.),
            11.,
        );
        commands.entity(status).insert(Caption::Status(i));
        commands.spawn((
            rect(30., 19., 96., 6.),
            BackgroundColor(Color::srgba(1., 1., 1., 0.1)),
            ChildOf(row),
        ));
        let clip = commands
            .spawn((
                Node {
                    overflow: Overflow::clip(),
                    ..rect(30., 19., 96., 7.)
                },
                Fill(i),
                ChildOf(row),
            ))
            .id();
        if let Some(bar) = handles.get("hud/healthbar_withglow_white") {
            let image = art(&mut commands, clip, bar.clone(), rect(0., 0., 96., 7.));
            commands.entity(image).insert(ImageNode {
                color: Color::srgb_u8(192, 192, 192),
                ..ImageNode::new(bar.clone()).with_mode(bevy::ui::widget::NodeImageMode::Stretch)
            });
        }
        for slot in 0..3 {
            commands.spawn((
                rect(130. + slot as f32 * 14., 14., 12., 12.),
                ImageNode::default(),
                Item { row: i, slot },
                ChildOf(row),
            ));
        }
        if i == 0 {
            signal(&mut commands, row, 255., 6., true);
            text(
                &mut commands,
                row,
                &font,
                "0",
                rect(274., 6., 25., 16.),
                12.,
            );
        }
    }
    for i in 0..4 {
        let row = commands
            .spawn((
                rect(20., 290. + i as f32 * 20., 300., 18.),
                BackgroundColor(Color::srgb_u8(35, 35, 35)),
                InfectedRow(i),
                ChildOf(panel),
            ))
            .id();
        let id = text(
            &mut commands,
            row,
            &font,
            "—",
            rect(20., 3., 132., 15.),
            12.,
        );
        commands.entity(id).insert(Caption::InfectedName(i));
        let score = text(
            &mut commands,
            row,
            &font,
            "—",
            rect(150., 0., 78., 18.),
            18.,
        );
        commands.entity(score).insert(Caption::Score(i));
        commands.spawn((
            rect(2., 1., 16., 16.),
            ImageNode::default(),
            Item { row: i, slot: 3 },
            ChildOf(row),
        ));
        let signal = signal(&mut commands, row, 255., 1., false);
        commands.entity(signal).insert(Item { row: i, slot: 4 });
    }
    commands.insert_resource(Artwork { images: handles });
}
fn signal(commands: &mut Commands, parent: Entity, x: f32, y: f32, background: bool) -> Entity {
    let root = commands
        .spawn((
            rect(x, y, 16., 16.),
            BackgroundColor(if background {
                Color::srgb_u8(28, 31, 24)
            } else {
                Color::NONE
            }),
            ChildOf(parent),
        ))
        .id();
    for i in 0..3 {
        commands.spawn((
            rect(
                3. + i as f32 * 3.,
                11. - i as f32 * 3.,
                2.,
                4. + i as f32 * 3.,
            ),
            BackgroundColor(Color::srgb_u8(71, 130, 48)),
            ChildOf(root),
        ));
    }
    root
}
#[allow(clippy::too_many_arguments)]
fn update(
    keys: Res<ButtonInput<KeyCode>>,
    windows: Query<&Window>,
    state: Res<Match>,
    squad: Res<Squad>,
    session: Res<SessionSettings>,
    frontend: Res<crate::game_menu::Frontend>,
    console: Res<crate::game_console::Console>,
    cinematic: Option<Res<crate::l4d2r_cinematic::MapLogic>>,
    artwork: Option<Res<Artwork>>,
    enemies: Query<&crate::game::Enemy>,
    mut nodes: Query<
        (
            &mut Node,
            Option<&Board>,
            Option<&SurvivorRow>,
            Option<&Fill>,
            Option<&Item>,
            Option<&InfectedRow>,
            Option<&mut ImageNode>,
            Option<&mut BackgroundColor>,
        ),
        Or<(
            With<Board>,
            With<SurvivorRow>,
            With<Fill>,
            With<Item>,
            With<InfectedRow>,
        )>,
    >,
    mut labels: Query<(&Caption, &mut Text)>,
    versus: (Option<Res<crate::versus::VersusMatch>>, Option<Res<crate::net_play::NetPlay>>,
        Query<(&mut Node, Option<&VersusDistance>), (Or<(With<VersusPanel>, With<VersusDistance>)>,
            Without<Board>, Without<SurvivorRow>, Without<Fill>, Without<Item>, Without<InfectedRow>)>),
) {
    let (versus, net, mut scores) = versus;
    let snapshot = if crate::net_play::guest() {
        net.as_ref().and_then(|n| n.versus_board.as_ref()).map(|(_, data)| *data)
    } else {
        versus.as_ref().filter(|v| !v.map.is_empty()).map(|v| v.board_snapshot())
    };
    static CAPTURE: std::sync::OnceLock<(bool, bool)> = std::sync::OnceLock::new();
    let (capture, capture_infected) = *CAPTURE.get_or_init(|| {
        let infected = std::env::args().any(|a| a == "--capture-scoreboard-infected");
        (
            infected || std::env::args().any(|a| a == "--capture-scoreboard"),
            infected,
        )
    });
    let visible = show(
        keys.pressed(KeyCode::Tab) || capture,
        capture || windows.iter().any(|w| w.focused),
        frontend.playing() && !state.paused,
        console.open,
        cinematic.as_ref().is_some_and(|c| c.active),
    );
    // The closed board does no roster scans, string building or asset work.
    if !visible {
        for (mut node, root, ..) in &mut nodes {
            if root.is_some() && node.display != Display::None {
                node.display = Display::None;
            }
        }
        return;
    }
    let versus_mode = crate::game_modes::current().versus_rules();
    for (mut node, bar) in &mut scores {
        if let Some(bar) = bar {
            let progress = snapshot.map_or(0., |v| v.lanes[bar.0]);
            node.width = vh(234. * progress / 4.8);
        } else {
            node.display = if versus_mode { Display::Flex } else { Display::None };
        }
    }
    let roles = roster(&session);
    let survivors: Vec<_> = roles
        .iter()
        .map(|role| {
            if *role == session.survivor && !state.infected {
                Some(&*state)
            } else {
                squad
                    .0
                    .iter()
                    .find(|m| {
                        m.model
                            .ends_with(&format!("survivor_{}.mdl", role.character()))
                    })
                    .map(|m| &m.state)
            }
        })
        .collect();
    let teams = state.infected || matches!(frontend.mode, 3 | 4 | 6 | 7) || capture_infected;
    let mut infected = vec![];
    if state.infected {
        infected.push(state.special_class);
    }
    if teams {
        for e in &enemies {
            if e.health > 0. {
                if let Some(role) = SpecialClass::ALL
                    .into_iter()
                    .find(|role| role.model() == e.model)
                {
                    if infected.len() < 4 {
                        infected.push(role);
                    }
                }
            }
        }
    }
    if capture_infected {
        infected = vec![
            SpecialClass::Hunter,
            SpecialClass::Smoker,
            SpecialClass::Boomer,
            SpecialClass::Spitter,
        ];
    }
    for (mut node, root, row, fill, item, infected_row, image, color) in &mut nodes {
        if root.is_some() {
            let display = if visible {
                Display::Flex
            } else {
                Display::None
            };
            if node.display != display {
                node.display = display;
            }
            continue;
        }
        if !visible {
            continue;
        }
        if let Some(row) = row {
            if let Some(mut color) = color {
                let selected = row.0 == 0 && !state.infected;
                let next = if selected {
                    Color::srgb_u8(143, 50, 19)
                } else {
                    Color::srgb_u8(129, 114, 89)
                };
                if color.0 != next {
                    color.0 = next;
                }
            }
        }
        if let Some(fill) = fill {
            let width = vh(96. * health_fraction(survivors[fill.0]) / 4.8);
            if node.width != width {
                node.width = width;
            }
        }
        if let Some(item) = item {
            if item.slot >= 3 {
                let handle = infected.get(item.row).and_then(|role| {
                    artwork
                        .as_ref()
                        .and_then(|a| a.images.get(&format!("infected_{}", role.name())))
                });
                let display = if (item.slot == 4 && item.row < infected.len()) || handle.is_some() {
                    Display::Flex
                } else {
                    Display::None
                };
                if node.display != display {
                    node.display = display;
                }
                if let (Some(handle), Some(mut image)) = (handle, image) {
                    if image.image != *handle {
                        image.image = handle.clone();
                    }
                }
                continue;
            }
            // Dead survivors carry nothing.
            let key = survivors[item.row].filter(|s| !s.dead).and_then(|s| match item.slot {
                0 => s.throwable.as_deref().map(|name| {
                    if name.contains("molotov") {
                        "hud/icon_molotov"
                    } else if name.contains("vomit") {
                        "hud/icon_boomer_bile"
                    } else {
                        "hud/icon_pipebomb"
                    }
                }),
                1 => s.medkit.then_some("hud/icon_first_aid_kit"),
                _ => {
                    if s.adrenaline {
                        Some("hud/icon_adrenaline")
                    } else {
                        s.pills.then_some("hud/icon_painpills")
                    }
                }
            });
            let handle = key.and_then(|key| artwork.as_ref().and_then(|a| a.images.get(key)));
            let display = if handle.is_some() {
                Display::Flex
            } else {
                Display::None
            };
            if node.display != display {
                node.display = display;
            }
            if let (Some(handle), Some(mut image)) = (handle, image) {
                if image.image != *handle {
                    image.image = handle.clone();
                }
                let crop = Some(Rect::from_corners(Vec2::ZERO, Vec2::splat(64.)));
                if image.rect != crop {
                    image.rect = crop;
                    image.image_mode = bevy::ui::widget::NodeImageMode::Stretch;
                }
            }
        }
        if infected_row.is_some() {
            let display = if teams { Display::Flex } else { Display::None };
            if node.display != display {
                node.display = display;
            }
        }
    }
    if !visible {
        return;
    }
    for (caption, mut text) in &mut labels {
        let next = match *caption {
            // Online: the players' own names (bots keep the survivor's).
            Caption::Name(i) if crate::net_flow::online() => {
                if roles[i] == session.survivor && !state.infected {
                    crate::game_chat::local_name()
                } else {
                    crate::net_play::player_of(roles[i].name()).unwrap_or_else(|| roles[i].name().to_owned())
                }
            }
            Caption::Name(i) => roles[i].name().to_owned(),
            Caption::Status(i) => survivors[i]
                .map_or("—", |s| {
                    if s.dead {
                        "DEAD"
                    } else if s.incap {
                        "DOWN"
                    } else {
                        ""
                    }
                })
                .to_owned(),
            Caption::InfectedName(i) => infected.get(i).map_or("—".into(), |role| {
                let mut name = role.name().to_owned();
                name[..1].make_ascii_uppercase();
                name
            }),
            Caption::VersusScore(i) => snapshot
                .map_or_else(|| "Total Score:  -".into(), |v| format!("Total Score:  {}", v.scores[i])),
            Caption::VersusChapter => snapshot.map_or_else(
                || "Distance unavailable".into(),
                |v| format!("Distance                    {} / {}",
                    crate::versus::distance_points(v.limit, &v.lanes), v.limit)),
            Caption::Score(i) => if i < infected.len() { "0" } else { "—" }.into(),
        };
        if text.0 != next {
            text.0 = next;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hold_tab_never_overlays_console_pause_cinematic_or_lost_focus() {
        assert!(show(true, true, true, false, false));
        assert!(!show(false, true, true, false, false));
        assert!(!show(true, false, true, false, false));
        assert!(!show(true, true, false, false, false));
        assert!(!show(true, true, true, true, false));
        assert!(!show(true, true, true, false, true));
    }
    #[test]
    fn health_clips_overheal_temporary_incap_and_dead_values() {
        let mut s = Match::new(&crate::game_state::tests_weapon());
        s.health = 90.;
        s.temporary = 40.;
        assert_eq!(health_fraction(Some(&s)), 1.);
        s.incap = true;
        s.incap_health = 150.;
        assert_eq!(health_fraction(Some(&s)), 0.5);
        s.dead = true;
        assert_eq!(health_fraction(Some(&s)), 0.);
        assert_eq!(health_fraction(None), 0.);
    }
}
