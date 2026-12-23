//! OPTIONS > Audio, laid out from retail resource/ui/l4d360ui/audio.res
//! (PC) and checked against live retail at 1280 x 720 (2 Dec):
//! - rows 360 lines wide at c-180, 20 lines apart from y 110 (on screen
//!   1.5 y - 27.25 at 720p), DefaultBold labels in capitals (AllCaps);
//! - drop-down rows (DropDownButton, CL4D360HybridButton::Paint 1005b700
//!   style 3) draw their current choice right-aligned in DefaultMedium, in
//!   the row's text colour; open, the value goes and the flyout
//!   (DropDown*.res, 156 lines wide, 20-line rows) opens at the row's right;
//! - sliders (SliderControl 100715b0 / 100717e0) end in a 125 x 10
//!   ContinuousProgressBar: a 64-grey outline, a dark fill, the value in
//!   100 grey from the left, and a 4 x 16 PnlDefaultMark (100 grey) at the
//!   default; a disabled slider hides its bar;
//! - DONE is a RedButton (style 5), idle text 0 128 128;
//! - focused rows draw the blotch and two red lines fading in to the middle
//!   and out again.
//! The rewrite has no voice chat, so the voice rows show retail's
//! voice-off state, disabled. Speaker configuration, sound quality and
//! captioning are kept but not used yet (no surround output, one quality,
//! no captions); Steam Cloud's footer is left out.
use super::*;
use bevy::input::touch::{TouchInput, TouchPhase};

/// A drop-down field: 0 speakers, 1 sound quality, 2 captioning.
pub(crate) const SPEAKERS: [&str; 5] = ["Headphones", "2 Speakers", "4 Speakers", "5.1 Speakers", "7.1 Speakers"];
pub(crate) const QUALITY: [&str; 3] = ["High", "Medium", "Low"];
pub(crate) const CAPTIONS: [&str; 3] = ["None", "Subtitles Only", "Full Captions"];
fn choices(field: u8) -> &'static [&'static str] {
    match field {
        0 => &SPEAKERS,
        1 => &QUALITY,
        _ => &CAPTIONS,
    }
}

/// The open drop-down (field + 1; 0 none).
static OPEN: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
pub(crate) fn open() -> Option<u8> {
    match OPEN.load(std::sync::atomic::Ordering::Relaxed) {
        0 => None,
        n => Some(n - 1),
    }
}
pub(crate) fn set_open(field: Option<u8>) {
    OPEN.store(field.map_or(0, |f| f + 1), std::sync::atomic::Ordering::Relaxed);
}

/// A slider: 0 game volume, 1 music volume.
#[derive(Component, Clone, Copy)]
pub(crate) struct AudioBar(pub u8);
#[derive(Component)]
pub(crate) struct AudioFill(u8);
#[derive(Component)]
pub(crate) struct AudioMark(u8);
/// A drop-down row's current choice.
#[derive(Component)]
pub(crate) struct AudioValue(u8);
#[derive(Component)]
pub(crate) struct AudioFlyout(u8);

const X: f32 = 370.;
const WIDE: f32 = 540.;
const TALL: f32 = 22.5;
fn top(y: f32) -> f32 {
    1.5 * y - 27.25
}
/// Slider bar and default mark (720p pixels, measured on live retail).
const BAR: (f32, f32) = (125., 10.);
const MARK: (f32, f32) = (4., 16.);
const BAR_LINE: Color = Color::srgb(64. / 255., 64. / 255., 64. / 255.);
const BAR_DARK: Color = Color::srgb(26. / 255., 26. / 255., 26. / 255.);
const BAR_FILL: Color = Color::srgb(100. / 255., 100. / 255., 100. / 255.);
/// RedButton's idle text (1005b700: 0xff808000).
pub(crate) const RED_BUTTON: Color = Color::srgb(0., 128. / 255., 128. / 255.);
const DISABLED: Color = Color::srgb(88. / 255., 97. / 255., 104. / 255.);
/// The defaults the marks show (game_audio::Settings::default).
fn default_value(slider: u8) -> f32 {
    let d = game_audio::Settings::default();
    if slider == 0 { d.volume } else { d.music }
}

fn value_text(commands: &mut Commands, parent: Entity, font: &Handle<Font>, text: &str, color: Option<Color>) -> Entity {
    let mut e = commands.spawn((
        Text::new(text),
        TextFont { font: bevy::text::FontSource::Handle(font.clone()), font_size: FontSize::Vh(16.6 / 7.2), ..default() },
        TextLayout::new(Justify::Right, bevy::text::LineBreak::NoWrap),
        // As wide as the text, so `right` puts it flush with the row's end.
        Node { position_type: PositionType::Absolute, right: px(0.), top: vh(2.2 / 7.2), ..default() },
        Pickable::IGNORE,
        ChildOf(parent),
    ));
    if let Some(color) = color {
        e.insert(TextColor(color));
    }
    e.id()
}

fn bar(commands: &mut Commands, parent: Entity, slider: Option<u8>) {
    let frame = commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                right: px(0.),
                top: vh((TALL - BAR.1) * 0.5 / 7.2),
                width: vh(BAR.0 / 7.2),
                height: vh(BAR.1 / 7.2),
                border: UiRect::all(vh(1. / 7.2)),
                ..default()
            },
            BackgroundColor(BAR_DARK),
            BorderColor::all(BAR_LINE),
            ChildOf(parent),
        ))
        .id();
    let Some(slider) = slider else { return };
    commands.entity(frame).insert((Button, AudioBar(slider)));
    commands.spawn((
        Node { position_type: PositionType::Absolute, left: px(0.), top: px(0.), bottom: px(0.), width: percent(0.), ..default() },
        BackgroundColor(BAR_FILL),
        AudioFill(slider),
        Pickable::IGNORE,
        ChildOf(frame),
    ));
    commands.spawn((
        Node {
            position_type: PositionType::Absolute,
            top: vh((TALL - MARK.1) * 0.5 / 7.2),
            width: vh(MARK.0 / 7.2),
            height: vh(MARK.1 / 7.2),
            right: vh((BAR.0 - MARK.0) * (1. - default_value(slider)) / 7.2),
            ..default()
        },
        BackgroundColor(BAR_FILL),
        AudioMark(slider),
        Pickable::IGNORE,
        ChildOf(parent),
    ));
}

/// A row that does nothing here (no voice chat): its label disabled and
/// its value (or bar, hidden as on a disabled slider) beside it.
fn disabled_row(commands: &mut Commands, panel: Entity, font: &Handle<Font>, label: &str, y: f32, value: &str) {
    let row = disabled_label(commands, panel, label, font, rect(X, top(y), WIDE, TALL));
    if !value.is_empty() {
        value_text(commands, row, font, value, Some(DISABLED));
    }
}

pub(super) fn setup(commands: &mut Commands, panel: Entity, font: &Handle<Font>) {
    for (slider, label, y) in [(0u8, "GAME VOLUME", 110.), (1, "MUSIC VOLUME", 130.)] {
        let row = hybrid_button(commands, panel, label, font, rect(X, top(y), WIDE, TALL), ButtonAction::AudioSlider(slider), Hybrid::Row);
        bar(commands, row, Some(slider));
    }
    for (field, label, y) in [(0u8, "SPEAKER CONFIGURATION", 150.), (1, "SOUND QUALITY", 170.), (2, "CAPTIONING", 190.)] {
        let row = hybrid_button(commands, panel, label, font, rect(X, top(y), WIDE, TALL), ButtonAction::AudioDrop(field), Hybrid::Row);
        let value = value_text(commands, row, font, "", None);
        commands.entity(value).insert(AudioValue(field));
        let rows = choices(field).len();
        let flyout = flyout_panel(
            commands,
            panel,
            Node { display: Display::None, ..rect(X + WIDE, top(y), 234., FLYOUT_ROW * rows as f32 + 7.5) },
            TALL,
        );
        commands.entity(flyout).insert((AudioFlyout(field), GlobalZIndex(120)));
        for (index, choice) in choices(field).iter().enumerate() {
            hybrid_button(
                commands,
                flyout,
                choice,
                font,
                rect(12., FLYOUT_TEXT + index as f32 * FLYOUT_ROW, 210., FLYOUT_ROW),
                ButtonAction::AudioChoose(field, index as u8),
                Hybrid::Flyout,
            );
        }
    }
    // Voice chat: retail's state with voice off.
    disabled_row(commands, panel, font, "ENABLE VOICE IN THIS GAME", 230., "Disabled");
    disabled_row(commands, panel, font, "VOICE COMMUNICATION STYLE", 250., "Push to Talk");
    disabled_row(commands, panel, font, "MICROPHONE SENSITIVITY", 270., "");
    disabled_row(commands, panel, font, "VOICE TRANSMIT VOLUME", 290., "");
    disabled_row(commands, panel, font, "VOICE RECEIVE VOLUME", 310., "");
    disabled_row(commands, panel, font, "BOOST MICROPHONE GAIN", 330., "Disabled");
    disabled_label(commands, panel, "TEST MICROPHONE", font, rect(X, top(350.), 300., TALL));
    let done = hybrid_button(commands, panel, "DONE", font, rect(X, top(370.), 300., TALL), ButtonAction::Back, Hybrid::Row);
    commands.entity(done).insert(IdleColor(RED_BUTTON));
    // Btn3rdPartyCredits (DialogButton, centred at c-140..c+140): retail
    // lists the audio libraries it ships; the rewrite has none of them.
    let credits = commands
        .spawn((Node { justify_content: JustifyContent::Center, ..rect(430., top(410.), 420., TALL) }, ChildOf(panel)))
        .id();
    commands.spawn((
        Text::new("3RD PARTY AUDIO TECHNOLOGY"),
        TextFont { font: bevy::text::FontSource::Handle(font.clone()), font_size: FontSize::Vh(19. / 7.2), ..default() },
        TextColor(Color::srgb_u8(125, 125, 125)),
        TextLayout::new(Justify::Center, bevy::text::LineBreak::NoWrap),
        ChildOf(credits),
    ));
}


/// Values, bars and the open drop-down.
#[allow(clippy::too_many_arguments)]
pub(crate) fn presentation(
    frontend: Res<Frontend>,
    settings: Res<game_audio::Settings>,
    mut values: Query<(&AudioValue, &mut Text, &mut Visibility)>,
    mut fills: Query<(&AudioFill, &mut Node), (Without<AudioFlyout>, Without<AudioMark>)>,
    mut flyouts: Query<(&AudioFlyout, &mut Node), (Without<AudioFill>, Without<AudioMark>)>,
) {
    if frontend.page != Page::Audio {
        if open().is_some() {
            set_open(None);
        }
        return;
    }
    // `--capture-audio-open`: SPEAKER CONFIGURATION's flyout shows.
    static CAPTURE: std::sync::Once = std::sync::Once::new();
    CAPTURE.call_once(|| {
        if std::env::args().any(|a| a == "--capture-audio-open") {
            set_open(Some(0));
        }
    });
    let open = open();
    for (value, mut text, mut visibility) in &mut values {
        let index = settings.choice(value.0) as usize;
        let next = choices(value.0).get(index).copied().unwrap_or("");
        if text.0 != next {
            text.0 = next.to_string();
        }
        // Open: the flyout shows the choices instead.
        visibility.set_if_neq(if open == Some(value.0) { Visibility::Hidden } else { Visibility::Inherited });
    }
    for (fill, mut node) in &mut fills {
        let width = percent(100. * if fill.0 == 0 { settings.volume } else { settings.music });
        if node.width != width {
            node.width = width;
        }
    }
    for (flyout, mut node) in &mut flyouts {
        let display = if open == Some(flyout.0) { Display::Flex } else { Display::None };
        if node.display != display {
            node.display = display;
        }
    }
}

const VOLUME_STEP: f32 = 0.05;

fn volume_fraction(local_x: f32) -> f32 {
    ((local_x + 0.5).clamp(0., 1.) / VOLUME_STEP).round() * VOLUME_STEP
}

#[derive(Clone, Copy)]
pub(crate) struct SliderTouch {
    id: u64,
    window: Entity,
    slider: u8,
}

/// Capture one finger on the bar. Raw touch messages preserve the final
/// position and even a fast start/end that arrives in one update.
fn touch_slider(
    capture: &mut Option<SliderTouch>,
    event: &TouchInput,
    sample: impl FnOnce(Option<u8>) -> Option<(u8, f32)>,
) -> Option<(u8, f32)> {
    match event.phase {
        TouchPhase::Started if capture.is_none() => {
            let (slider, x) = sample(None)?;
            *capture = Some(SliderTouch { id: event.id, window: event.window, slider });
            Some((slider, volume_fraction(x)))
        }
        TouchPhase::Moved | TouchPhase::Ended | TouchPhase::Canceled => {
            let owner = (*capture).filter(|t| t.id == event.id && t.window == event.window)?;
            if event.phase != TouchPhase::Moved {
                *capture = None;
            }
            if event.phase == TouchPhase::Canceled {
                return None;
            }
            let (_, x) = sample(Some(owner.slider))?;
            Some((owner.slider, volume_fraction(x)))
        }
        _ => None,
    }
}

fn slider_hit(local: Vec2) -> bool {
    local.x.abs() <= 0.5 && local.y.abs() <= TALL / (2. * BAR.1)
}

/// Return the owner for this frame, including the final release sample.
/// A press and release can both arrive before the next update.
fn mouse_slider(
    capture: &mut Option<u8>,
    mouse: &ButtonInput<MouseButton>,
    hit: impl FnOnce() -> Option<u8>,
) -> Option<u8> {
    if mouse.just_pressed(MouseButton::Left) {
        *capture = hit();
    }
    if mouse.pressed(MouseButton::Left) {
        *capture
    } else {
        let owner = capture.take();
        owner.filter(|_| mouse.just_released(MouseButton::Left))
    }
}

/// Sliders respond to mouse, touch or keyboard while the audio page is open.
pub(crate) fn sliders(
    frontend: Res<Frontend>,
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    windows: Query<&Window>,
    bars: Query<(&AudioBar, &Interaction, &ComputedNode, &UiGlobalTransform, &InheritedVisibility)>,
    rows: Query<(&Action, &Interaction)>,
    mut settings: ResMut<game_audio::Settings>,
    mut dragging: Local<Option<u8>>,
    mut touch: Local<Option<SliderTouch>>,
    mut touch_input: MessageReader<TouchInput>,
) {
    if frontend.page != Page::Audio {
        *dragging = None;
        *touch = None;
        touch_input.clear();
        return;
    }
    if touch.is_some_and(|t| windows.get(t.window).is_err()) {
        *touch = None;
    }
    let mut touch_owned_frame = touch.is_some();
    let mut changed = false;
    for event in touch_input.read() {
        let result = touch_slider(&mut touch, event, |active| {
            let physical = event.position * windows.get(event.window).ok()?.scale_factor();
            bars.iter().find_map(|(bar, _, node, transform, visible)| {
                if !visible.get() || active.is_some_and(|id| bar.0 != id) {
                    return None;
                }
                let local = node.normalize_point(*transform, physical)?;
                // The visible 10px bar is thin on a phone. Use its full
                // row height as the touch target without changing its look.
                (active.is_some() || slider_hit(local)).then_some((bar.0, local.x))
            })
        });
        if let Some((slider, value)) = result {
            changed |= settings.set_slider(slider, value);
            touch_owned_frame = true;
        }
    }
    if touch_owned_frame {
        *dragging = None;
    } else {
        let window = windows.iter().find(|w| w.focused);
        let cursor = window.and_then(|w| w.physical_cursor_position());
        let active = mouse_slider(&mut dragging, &mouse, || {
            let point = cursor?;
            bars.iter().find_map(|(bar, interaction, node, transform, visible)| {
                if !visible.get() {
                    return None;
                }
                let local = node.normalize_point(*transform, point)?;
                // Allow the part of the row above and below the thin track,
                // but never start a drag on a label or through an overlay.
                let pressed = *interaction == Interaction::Pressed || rows.iter().any(|(action, state)| {
                    matches!(action.0, ButtonAction::AudioSlider(id) if id == bar.0)
                        && *state == Interaction::Pressed
                });
                (pressed && slider_hit(local)).then_some(bar.0)
            })
        });
        if let (Some(id), Some(point)) = (active, cursor) {
            for (bar, _, node, transform, visible) in &bars {
                if bar.0 == id && visible.get()
                    && let Some(local) = node.normalize_point(*transform, point)
                {
                    changed |= settings.set_slider(id, volume_fraction(local.x));
                    break;
                }
            }
        } else if window.is_none() {
            *dragging = None;
        }
    }
    let step = if keys.just_pressed(KeyCode::ArrowRight) {
        0.05
    } else if keys.just_pressed(KeyCode::ArrowLeft) {
        -0.05
    } else {
        0.
    };
    if step != 0. {
        for (action, interaction) in &rows {
            if let (ButtonAction::AudioSlider(s), Interaction::Hovered | Interaction::Pressed) = (action.0, interaction) {
                let now = settings.slider(s);
                changed |= settings.set_slider(s, ((now + step) / 0.05).round() * 0.05);
            }
        }
    }
    if changed {
        settings.save();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mouse_keeps_original_channel_through_release() {
        let mut mouse = ButtonInput::default();
        let mut capture = None;
        for id in [0, 1] {
            mouse.press(MouseButton::Left);
            assert_eq!(mouse_slider(&mut capture, &mouse, || Some(id)), Some(id));
            mouse.clear();
            assert_eq!(mouse_slider(&mut capture, &mouse, || unreachable!()), Some(id));
            mouse.release(MouseButton::Left);
            assert_eq!(mouse_slider(&mut capture, &mouse, || unreachable!()), Some(id));
            assert_eq!(capture, None);
            mouse.clear();
            assert_eq!(mouse_slider(&mut capture, &mouse, || unreachable!()), None);
        }
    }

    #[test]
    fn quick_click_samples_once_and_respects_bar_bounds() {
        let mut mouse = ButtonInput::default();
        mouse.press(MouseButton::Left);
        mouse.release(MouseButton::Left);
        let mut capture = None;
        assert_eq!(mouse_slider(&mut capture, &mouse, || Some(1)), Some(1));
        assert_eq!(capture, None);
        assert!(slider_hit(Vec2::new(-0.5, 1.0)));
        assert!(slider_hit(Vec2::new(0.5, -1.0)));
        assert!(!slider_hit(Vec2::new(-0.51, 0.)));
        assert!(!slider_hit(Vec2::new(0., 1.2)));
    }

    fn event(phase: TouchPhase, id: u64, window: Entity) -> TouchInput {
        TouchInput { phase, id, window, position: Vec2::ZERO, force: None }
    }

    #[test]
    fn touch_sliders_track_both_channels_at_five_percent_steps() {
        let mut state = None;
        let window = Entity::from_raw_u32(1).unwrap();
        assert_eq!(touch_slider(&mut state, &event(TouchPhase::Started, 1, window),
            |active| { assert_eq!(active, None); Some((0, 0.114)) }), Some((0, 0.6)));
        assert_eq!(touch_slider(&mut state, &event(TouchPhase::Moved, 1, window),
            |active| Some((active.unwrap(), 1.))), Some((0, 1.)));
        assert_eq!(touch_slider(&mut state, &event(TouchPhase::Ended, 1, window),
            |active| Some((active.unwrap(), -0.9))), Some((0, 0.)));
        assert!(state.is_none());
        assert_eq!(touch_slider(&mut state, &event(TouchPhase::Started, 2, window),
            |_| Some((1, -0.29))), Some((1, 0.2)));
        assert_eq!(touch_slider(&mut state, &event(TouchPhase::Ended, 2, window),
            |active| Some((active.unwrap(), 0.))), Some((1, 0.5)));
        assert!(state.is_none());
    }

    #[test]
    fn touch_slider_ignores_off_bar_starts_other_fingers_windows_and_cancellation() {
        let mut state = None;
        let window = Entity::from_raw_u32(1).unwrap();
        let other = Entity::from_raw_u32(2).unwrap();
        assert_eq!(touch_slider(&mut state, &event(TouchPhase::Started, 1, window), |_| None), None);
        assert_eq!(touch_slider(&mut state, &event(TouchPhase::Moved, 1, window), |_| unreachable!()), None);
        touch_slider(&mut state, &event(TouchPhase::Started, 2, window), |_| Some((1, 0.)));
        assert_eq!(touch_slider(&mut state, &event(TouchPhase::Started, 3, window), |_| unreachable!()), None);
        assert_eq!(touch_slider(&mut state, &event(TouchPhase::Moved, 3, window), |_| unreachable!()), None);
        assert_eq!(touch_slider(&mut state, &event(TouchPhase::Ended, 2, other), |_| unreachable!()), None);
        assert!(state.is_some());
        assert_eq!(touch_slider(&mut state, &event(TouchPhase::Canceled, 2, window), |_| unreachable!()), None);
        assert!(state.is_none());
        assert_eq!(touch_slider(&mut state, &event(TouchPhase::Ended, 2, window), |_| unreachable!()), None);
    }
}
