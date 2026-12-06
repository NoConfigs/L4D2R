//! The main menu's remaining entries, filled from the player's own install:
//! the EXTRAS flyout (retail ExtrasFlyout.res: Developer Commentary, Credits,
//! Add-ons), the CREDITS roll (credits.txt), ACHIEVEMENTS (the achievement
//! names and icons the game ships), FRIENDS (the Steam friends list) and the
//! STEAM ADD-ONS tab (the .vpk add-ons in the game's addons folders).
use super::*;
use bevy::input::mouse::{MouseScrollUnit, MouseWheel};
use l4d2_formats::kv::Kv;

/// A scrolling list (mouse wheel; the credits also roll on their own).
#[derive(Component)]
pub(crate) struct ScrollList {
    page: Page,
    /// Credits: scroll up by themselves (lines per second, 720p pixels).
    roll: f32,
}
/// The FRIENDS rows: (row, 0 name / 1 status).
#[derive(Component)]
pub(crate) struct FriendText(usize, u8);
/// The FRIENDS page's note line (no Steam, no friends).
#[derive(Component)]
pub(crate) struct FriendsNote;
const FRIEND_ROWS: usize = 40;

fn label(commands: &mut Commands, parent: Entity, font: &Handle<Font>, value: &str, size: f32, color: Color, node: Node) -> Entity {
    commands
        .spawn((
            Text::new(value),
            TextFont { font: bevy::text::FontSource::Handle(font.clone()), font_size: FontSize::Vh(size / 7.2), ..default() },
            TextColor(color),
            node,
            ChildOf(parent),
        ))
        .id()
}

/// A clipped column at (x, y) w x h whose child column scrolls.
fn scroll_area(commands: &mut Commands, panel: Entity, page: Page, roll: f32, node: Node) -> Entity {
    let clip = commands.spawn((Node { overflow: Overflow::clip(), ..node }, ChildOf(panel))).id();
    commands
        .spawn((
            Node { position_type: PositionType::Absolute, top: px(0.), left: px(0.), width: percent(100.), flex_direction: FlexDirection::Column, ..default() },
            ScrollList { page, roll },
            ChildOf(clip),
        ))
        .id()
}

/// EXTRAS: the retail flyout at the EXTRAS button's top right (`row`, `col`
/// of the button in the home list).
pub(super) fn extras_flyout(commands: &mut Commands, panel: Entity, font: &Handle<Font>, (x, y, owner): (f32, f32, f32)) {
    let flyout = flyout_panel(commands, panel, rect(x, y, 234., 3. * FLYOUT_ROW + 12.), owner);
    // Developer commentary needs the commentary nodes, which the rewrite
    // does not play: shown disabled, as retail shows unavailable entries.
    disabled_label(commands, flyout, "Developer Commentary", font, rect(12., FLYOUT_TEXT, 210., FLYOUT_ROW));
    for (row, (text, action)) in [("Credits", ButtonAction::Credits), ("Add-ons", ButtonAction::Addons)].into_iter().enumerate() {
        hybrid_button(
            commands,
            flyout,
            text,
            font,
            rect(12., FLYOUT_TEXT + (row + 1) as f32 * FLYOUT_ROW, 210., FLYOUT_ROW),
            action,
            Hybrid::Flyout,
        );
    }
}

/// The credits lines of credits.txt: the closing roll ("OuttroTemplate"),
/// each entry a line of text and the font it is drawn in.
pub(crate) fn credit_lines(text: &str) -> Vec<(String, String)> {
    let kv = Kv::parse(text);
    let root = kv.get("credits.txt").unwrap_or(&kv);
    let section = root.get("OuttroTemplate").or_else(|| root.get("IntroCreditsNames"));
    section
        .map(|s| {
            s.children()
                .iter()
                .filter_map(|c| Some((c.key.trim().to_string(), c.as_str()?.to_string())))
                .filter(|(_, font)| !font.eq_ignore_ascii_case("WeaponIcons"))
                .collect()
        })
        .unwrap_or_default()
}

/// CREDITS: credits.txt from the install, rolling up the screen.
pub(super) fn credits_content(commands: &mut Commands, panel: Entity, font: &Handle<Font>, assets: &mut SourceAssets) {
    let text = assets.read("credits.txt").map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
    let lines = credit_lines(&text);
    let list = scroll_area(commands, panel, Page::Credits, 40., rect(150., 128., 980., 335.));
    if lines.is_empty() {
        label(commands, list, font, "credits.txt was not found in the game files.", 19., Color::srgb(0.6, 0.6, 0.6), Node::default());
        return;
    }
    // Start below the box, so the roll comes in from the bottom.
    commands.spawn((Node { height: vh(335. / 7.2), ..default() }, ChildOf(list)));
    for (line, style) in lines {
        let lower = style.to_ascii_lowercase();
        let (size, color) = if lower.contains("large") || lower.contains("title") {
            (26., Color::WHITE)
        } else if lower.contains("label") || lower.contains("medium") {
            (21., Color::srgb(0.85, 0.75, 0.45))
        } else {
            (18., Color::srgb(0.75, 0.75, 0.75))
        };
        let shown = if line.is_empty() { " ".to_string() } else { line };
        label(commands, list, font, &shown, size, color, Node { margin: UiRect::vertical(vh(2. / 7.2)), ..default() });
    }
    commands.spawn((Node { height: vh(335. / 7.2), ..default() }, ChildOf(list)));
}

/// UTF-16 (with BOM) or UTF-8 text from the install.
fn decode(bytes: &[u8]) -> String {
    if bytes.len() >= 2 && bytes[0] == 0xFF && bytes[1] == 0xFE {
        let units: Vec<u16> = bytes[2..].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        String::from_utf16_lossy(&units)
    } else {
        String::from_utf8_lossy(bytes).into_owned()
    }
}

/// The achievements the game defines: (id, name, description), in the
/// order of the game's string table (ACH_<id>_NAME / ACH_<id>_DESC).
pub(crate) fn achievement_list(strings: &str) -> Vec<(String, String, String)> {
    let kv = Kv::parse(strings);
    let tokens = kv.get("lang").and_then(|l| l.get("Tokens")).unwrap_or(&kv);
    let mut out = Vec::new();
    for entry in tokens.children() {
        let Some(id) = entry.key.strip_suffix("_NAME").filter(|id| id.starts_with("ACH_")) else { continue };
        if out.iter().any(|(known, _, _): &(String, String, String)| known == id) {
            continue;
        }
        let desc = tokens.str(&format!("{id}_DESC")).unwrap_or("").to_string();
        out.push((id.to_string(), entry.as_str().unwrap_or("").to_string(), desc));
    }
    out
}

pub(super) fn achievements_back(
    commands: &mut Commands,
    panel: Entity,
    font: &Handle<Font>,
) -> Entity {
    // Keep the 48-high touch target in the header, outside the scroll area's
    // clipping and clear of the title at x=130.
    button(
        commands,
        panel,
        "BACK",
        font,
        Node {
            align_items: AlignItems::Center,
            justify_content: JustifyContent::Center,
            ..rect(18., 12., 96., 48.)
        },
        ButtonAction::Back,
    )
}

/// ACHIEVEMENTS: every achievement the game defines, with its icon. The
/// rewrite does not record unlocks yet, so all show locked.
pub(super) fn achievements_content(
    commands: &mut Commands,
    panel: Entity,
    font: &Handle<Font>,
    assets: &mut SourceAssets,
    images: &mut Assets<Image>,
) {
    let strings = assets.read("resource/left4dead2_english.txt").map(|b| decode(&b)).unwrap_or_default();
    let list = achievement_list(&strings);
    let total = list.len();
    label(
        commands,
        panel,
        font,
        &format!("0 of {total} achievements earned"),
        19.,
        Color::srgb(0.85, 0.75, 0.45),
        rect(150., 95., 900., 28.),
    );
    let column = scroll_area(commands, panel, Page::Achievements, 0., rect(150., 128., 980., 335.));
    if list.is_empty() {
        label(commands, column, font, "No achievements were found in the game files.", 19., Color::srgb(0.6, 0.6, 0.6), Node::default());
        return;
    }
    for (id, name, desc) in list {
        let row = commands
            .spawn((
                Node { height: vh(56. / 7.2), flex_shrink: 0., align_items: AlignItems::Center, column_gap: vh(12. / 7.2), ..default() },
                ChildOf(column),
            ))
            .id();
        let path = format!("materials/vgui/achievements/{}.vtf", id.to_ascii_lowercase());
        let icon = if assets.exists(&path) { image(assets, images, &path) } else { Handle::default() };
        // Locked: the icon dimmed, as the retail list greys unearned ones.
        commands.spawn((
            ImageNode::new(icon).with_color(Color::srgba(0.45, 0.45, 0.45, 1.)),
            Node { width: vh(48. / 7.2), height: vh(48. / 7.2), flex_shrink: 0., ..default() },
            ChildOf(row),
        ));
        let text = commands.spawn((Node { flex_direction: FlexDirection::Column, ..default() }, ChildOf(row))).id();
        label(commands, text, font, &name, 20., Color::srgb(0.8, 0.8, 0.8), Node::default());
        label(commands, text, font, &desc, 16., Color::srgb(0.55, 0.55, 0.55), Node::default());
    }
}

/// FRIENDS: the Steam friends list, refreshed while the page shows.
pub(super) fn friends_content(commands: &mut Commands, panel: Entity, font: &Handle<Font>) {
    commands.spawn((Text::new(""), TextFont { font: bevy::text::FontSource::Handle(font.clone()), font_size: FontSize::Vh(19. / 7.2), ..default() }, TextColor(Color::srgb(0.6, 0.6, 0.6)), rect(150., 95., 900., 28.), FriendsNote, ChildOf(panel)));
    let list = scroll_area(commands, panel, Page::Friends, 0., rect(150., 128., 980., 335.));
    for row in 0..FRIEND_ROWS {
        let line = commands
            .spawn((Node { height: vh(30. / 7.2), flex_shrink: 0., display: Display::None, ..default() }, FriendText(row, 2), ChildOf(list)))
            .id();
        let name = label(commands, line, font, "", 21., Color::WHITE, Node { width: vh(520. / 7.2), ..default() });
        commands.entity(name).insert(FriendText(row, 0));
        let status = label(commands, line, font, "", 19., Color::srgb(0.6, 0.6, 0.6), Node::default());
        commands.entity(status).insert(FriendText(row, 1));
    }
}

/// Keeps FRIENDS current (Steam's list, every two seconds while shown).
pub(crate) fn friends_refresh(
    frontend: Res<Frontend>,
    time: Res<Time<Real>>,
    mut last: Local<Option<f64>>,
    mut texts: Query<(&FriendText, Option<&mut Text>, &mut Node, Option<&mut TextColor>), Without<FriendsNote>>,
    mut note: Query<&mut Text, With<FriendsNote>>,
) {
    if frontend.page != Page::Friends {
        *last = None;
        return;
    }
    let now = time.elapsed_secs_f64();
    if last.is_some_and(|t| now - t < 2.) {
        return;
    }
    *last = Some(now);
    let friends = crate::steam::friends();
    let message = if !crate::steam::available() {
        "Steam is not running: start Steam to see your friends.".to_string()
    } else if friends.is_empty() {
        "Your Steam friends list is empty.".to_string()
    } else {
        let online = friends.iter().filter(|f| f.1 != "Offline").count();
        format!("{online} of {} friends online", friends.len())
    };
    for mut text in &mut note {
        if text.0 != message {
            text.0 = message.clone();
        }
    }
    for (row, text, mut node, color) in &mut texts {
        let friend = friends.get(row.0);
        match (row.1, text) {
            (2, _) => {
                let display = if friend.is_some() { Display::Flex } else { Display::None };
                if node.display != display {
                    node.display = display;
                }
            }
            (part, Some(mut text)) => {
                let value = friend.map(|f| if part == 0 { f.0.clone() } else { f.1.clone() }).unwrap_or_default();
                if text.0 != value {
                    text.0 = value;
                }
                if part == 1 {
                    if let (Some(mut color), Some(f)) = (color, friend) {
                        // Steam's colours: in-game green, online blue.
                        let next = match f.1.as_str() {
                            "In-Game" => Color::srgb(0.56, 0.75, 0.29),
                            "Offline" => Color::srgb(0.45, 0.45, 0.45),
                            _ => Color::srgb(0.38, 0.66, 0.85),
                        };
                        if color.0 != next {
                            color.0 = next;
                        }
                    }
                }
            }
            _ => {}
        }
    }
}

/// The add-ons installed in the game (left4dead2/addons and its workshop
/// folder): file name and size, sorted by name.
pub(crate) fn installed_addons(root: &std::path::Path) -> Vec<(String, u64)> {
    let mut out = Vec::new();
    for dir in [root.join("left4dead2/addons"), root.join("left4dead2/addons/workshop")] {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("vpk")) {
                let size = entry.metadata().map_or(0, |m| m.len());
                out.push((path.file_name().unwrap_or_default().to_string_lossy().into_owned(), size));
            }
        }
    }
    out.sort_by(|a, b| a.0.to_lowercase().cmp(&b.0.to_lowercase()));
    out
}

/// STEAM ADD-ONS tab: the add-ons the game has installed.
pub(super) fn steam_addons(commands: &mut Commands, tab: Entity, font: &Handle<Font>, root: &std::path::Path) {
    let addons = installed_addons(root);
    let grey = Color::srgb(0.7, 0.7, 0.7);
    if addons.is_empty() {
        label(commands, tab, font, "No add-ons installed.", 21., Color::WHITE, rect(150., 200., 900., 30.));
        label(commands, tab, font, "Add-ons (.vpk) go in left4dead2/addons in the game folder.", 17., grey, rect(150., 235., 900., 26.));
        return;
    }
    label(commands, tab, font, &format!("{} add-ons installed", addons.len()), 19., grey, rect(150., 180., 900., 26.));
    let list = scroll_area(commands, tab, Page::Addons, 0., rect(150., 212., 980., 250.));
    for (name, size) in addons {
        let row = commands.spawn((Node { height: vh(28. / 7.2), flex_shrink: 0., ..default() }, ChildOf(list))).id();
        label(commands, row, font, &name, 19., Color::WHITE, Node { width: vh(760. / 7.2), ..default() });
        label(commands, row, font, &format!("{:.1} MB", size as f64 / 1_048_576.), 17., grey, Node::default());
    }
}

/// Mouse-wheel scrolling of the lists, and the credits' roll.
pub(crate) fn scroll_lists(
    frontend: Res<Frontend>,
    time: Res<Time<Real>>,
    mut wheel: MessageReader<MouseWheel>,
    mut lists: Query<(&ScrollList, &mut Node, &ComputedNode, &ChildOf)>,
    parents: Query<&ComputedNode>,
    windows: Query<&Window>,
    mut shown: Local<Option<Page>>,
) {
    let unit = windows.iter().next().map_or(1., |w| w.height() / 720.);
    let mut delta = 0.;
    for event in wheel.read() {
        delta += match event.unit {
            MouseScrollUnit::Line => event.y * 40.,
            MouseScrollUnit::Pixel => event.y / unit,
        };
    }
    let opened = *shown != Some(frontend.page);
    *shown = Some(frontend.page);
    for (list, mut node, computed, parent) in &mut lists {
        if list.page != frontend.page {
            continue;
        }
        let height = computed.size().y * computed.inverse_scale_factor() / unit;
        let view = parents.get(parent.parent()).map_or(335., |p| p.size().y * p.inverse_scale_factor() / unit);
        let max = (height - view).max(0.);
        let current = match node.top {
            Val::Vh(v) => -v * 7.2,
            _ => 0.,
        };
        let mut next = if opened { 0. } else { current - delta };
        next += list.roll * time.delta_secs();
        // The roll starts over once it has run off the top.
        if list.roll > 0. && next > max {
            next = 0.;
        }
        let next = next.clamp(0., max.max(0.));
        let top = vh(-next / 7.2);
        if node.top != top {
            node.top = top;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn credits_come_from_the_closing_roll() {
        let text = "\"credits.txt\"\n{\n\"IntroCreditsNames\"\n{\n\"A\" \"CreditsText\"\n}\n\"OuttroTemplate\"\n{\n\"V\" \"WeaponIcons\"\n\"Team\" \"CreditsLabel\"\n\"Someone\" \"CreditsText\"\n}\n}\n";
        assert_eq!(
            credit_lines(text),
            vec![("Team".to_string(), "CreditsLabel".to_string()), ("Someone".to_string(), "CreditsText".to_string())]
        );
        assert!(credit_lines("").is_empty());
    }

    #[test]
    fn achievements_pair_names_with_descriptions() {
        let text = "\"lang\"\n{\n\"Tokens\"\n{\n\"ACH_ONE_NAME\" \"One\"\n\"ACH_ONE_DESC\" \"Do one.\"\n\"[english]ACH_ONE_NAME\" \"One\"\n\"OTHER_NAME\" \"x\"\n\"ACH_TWO_NAME\" \"Two\"\n}\n}\n";
        assert_eq!(
            achievement_list(text),
            vec![
                ("ACH_ONE".to_string(), "One".to_string(), "Do one.".to_string()),
                ("ACH_TWO".to_string(), "Two".to_string(), String::new()),
            ]
        );
        let utf16: Vec<u8> = [0xFF, 0xFE].into_iter().chain("hi".encode_utf16().flat_map(|u| u.to_le_bytes())).collect();
        assert_eq!(decode(&utf16), "hi");
    }

    #[test]
    fn installed_addons_lists_vpks_from_both_folders() {
        let root = std::env::temp_dir().join(format!("l4d2r-addons-{}", std::process::id()));
        std::fs::create_dir_all(root.join("left4dead2/addons/workshop")).unwrap();
        std::fs::write(root.join("left4dead2/addons/b.vpk"), [0u8; 10]).unwrap();
        std::fs::write(root.join("left4dead2/addons/notes.txt"), "x").unwrap();
        std::fs::write(root.join("left4dead2/addons/workshop/A.vpk"), [0u8; 4]).unwrap();
        assert_eq!(installed_addons(&root), vec![("A.vpk".to_string(), 4), ("b.vpk".to_string(), 10)]);
        let _ = std::fs::remove_dir_all(&root);
    }
}
