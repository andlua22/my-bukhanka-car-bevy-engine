//! Whose work is in the game: the list `scripts/credits.py` made, on one scrolling page of the main
//! menu. The licence texts themselves are too long to read here; they are in a file beside the game.

use std::collections::BTreeMap;

use bevy::input::ButtonState;
use bevy::input::keyboard::KeyboardInput;
use bevy::picking::Pickable;
use bevy::prelude::*;

use super::tabs::{card, scrolling};
use super::theme::{Fonts, GAP, MUTED, TEXT, bold, editor_has_the_pad, text};
use crate::bukhanka::i18n::{LocKey, Msg};
use crate::bukhanka::state::AppState;

const LIST: &str = include_str!("../../../assets/credits.tsv");
/// Where the texts are, from the folder the game is in.
pub const TEXTS_FILE: &str = "assets/THIRD_PARTY_LICENSES.txt";

/// A press of an arrow or of the d-pad, in pixels of the list.
const STEP_PX: f32 = 60.0;
const PAGE_PX: f32 = 320.0;
/// The d-pad held this long goes on by itself, this fast.
const HELD_AFTER_S: f32 = 0.35;
const HELD_PX_PER_S: f32 = 900.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Crate,
    Font,
    /// Data or code of someone else within a crate.
    Data,
    /// The standard library and what it is made of.
    Std,
}

#[derive(Debug, Clone, Copy)]
pub struct Entry {
    pub kind: Kind,
    /// `L`, `W` or both: the builds it is in.
    pub platforms: &'static str,
    pub name: &'static str,
    /// Of a crate only.
    pub version: &'static str,
    /// Empty where none was found at the source.
    pub licence: &'static str,
    /// The copyright of a font, where the rest comes from.
    pub detail: &'static str,
}

/// Every line of the list, of both builds.
pub fn entries() -> impl Iterator<Item = Entry> {
    LIST.lines().filter(|line| !line.starts_with('#')).filter_map(|line| {
        let mut fields = line.split('\t');
        let mut next = || fields.next();
        let kind = match next()? {
            "crate" => Kind::Crate,
            "font" => Kind::Font,
            "data" => Kind::Data,
            "std" => Kind::Std,
            _ => return None,
        };
        let (platforms, name) = (next()?, next()?);
        let version = if kind == Kind::Crate { next()? } else { "" };
        let licence = next()?;
        let detail = next().unwrap_or("");
        Some(Entry { kind, platforms, name, version, licence, detail })
    })
}

/// The list that the keys and the d-pad scroll.
#[derive(Component)]
pub struct CreditsList;

pub struct CreditsPlugin;

impl Plugin for CreditsPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, scroll.run_if(in_state(AppState::MainMenu)));
    }
}

fn plain(said: impl Into<String>) -> Msg {
    LocKey::Plain.with(said.into())
}

/// The page, for the build that is running.
pub(super) fn build(parent: &mut ChildSpawnerCommands, fonts: &Fonts) {
    let here = if cfg!(windows) { 'W' } else { 'L' };
    let all: Vec<Entry> = entries().filter(|e| e.platforms.contains(here)).collect();
    let of = |kind| all.iter().filter(move |e| e.kind == kind);
    parent.spawn(text(fonts, LocKey::CreditsTexts.with(TEXTS_FILE), 12.0, TEXT));
    parent.spawn(text(fonts, LocKey::CreditsScroll, 11.0, MUTED));
    // The height is of the window: the page under it keeps its place.
    let frame = Node { width: percent(100), height: vh(58), flex_direction: FlexDirection::Column, ..default() };
    parent.spawn((frame, Pickable::IGNORE)).with_children(|frame| {
        let list = scrolling(frame, |list| {
            card(list, fonts, LocKey::CreditsFonts, shut()).with_children(|card| {
                for font in of(Kind::Font) {
                    card.spawn(bold(fonts, plain(format!("{}  ·  {}", font.name, font.licence)), 12.0, TEXT));
                    card.spawn(text(fonts, plain(font.detail), 11.0, MUTED));
                }
            });
            card(list, fonts, LocKey::CreditsData, shut()).with_children(|card| {
                for data in of(Kind::Data) {
                    let licence: Msg = match data.licence {
                        "" => LocKey::CreditsUnstated.into(),
                        said => plain(said),
                    };
                    let title = LocKey::CreditsNamed.with(data.name).with(licence);
                    card.spawn(bold(fonts, title, 12.0, TEXT));
                    card.spawn(text(fonts, plain(data.detail), 11.0, MUTED));
                }
            });
            card(list, fonts, LocKey::CreditsRust.with("Rust"), shut()).with_children(|card| {
                let lines: Vec<String> = of(Kind::Std).map(|e| format!("{}  ·  {}", e.name, e.licence)).collect();
                card.spawn(text(fonts, plain(lines.join("\n")), 11.0, TEXT));
            });
            let count = of(Kind::Crate).count();
            card(list, fonts, LocKey::CreditsCrates.with(count), shut()).with_children(|card| {
                // What the licences ask to be told: where this source is, and whose that data is.
                let mpl: Vec<String> = of(Kind::Crate)
                    .filter(|e| e.licence == "MPL-2.0")
                    .map(|e| format!("crates.io/crates/{}/{}", e.name, e.version))
                    .collect();
                let mpl = LocKey::CreditsMpl.with("MPL-2.0").with(mpl.join("\n"));
                card.spawn(text(fonts, mpl, 11.0, TEXT));
                let unicode = LocKey::CreditsUnicode.with("Unicode-3.0").with("Unicode, Inc.");
                card.spawn(text(fonts, unicode, 11.0, TEXT));
                let mut by_licence: BTreeMap<&str, Vec<String>> = BTreeMap::new();
                for e in of(Kind::Crate) {
                    by_licence.entry(e.licence).or_default().push(format!("{} {}", e.name, e.version));
                }
                for (licence, crates) in by_licence {
                    let title = plain(format!("{licence}  ({})", crates.len()));
                    card.spawn((bold(fonts, title, 12.0, TEXT), Node { margin: UiRect::top(px(GAP)), ..default() }));
                    card.spawn(text(fonts, plain(crates.join(",  ")), 11.0, MUTED));
                }
            });
        });
        frame.commands().entity(list).insert(CreditsList);
    });
}

/// A card that keeps its height in a list that scrolls.
fn shut() -> Node {
    Node { flex_shrink: 0.0, ..default() }
}

/// The wheel and the bar are the list's own. Up, down, the page keys and the d-pad are given here:
/// nothing on the page but the way back takes the focus.
fn scroll(
    time: Res<Time<Real>>,
    mut keys: MessageReader<KeyboardInput>,
    pads: Query<&Gamepad>,
    mut lists: Query<(&ComputedNode, &mut ScrollPosition), With<CreditsList>>,
    mut held_s: Local<f32>,
    mut editor: Local<bool>,
) {
    if editor_has_the_pad(&mut editor) {
        keys.clear();
        return;
    }
    let mut by = 0.0;
    for key in keys.read().filter(|k| k.state == ButtonState::Pressed) {
        by += match key.key_code {
            KeyCode::ArrowDown => STEP_PX,
            KeyCode::ArrowUp => -STEP_PX,
            KeyCode::PageDown => PAGE_PX,
            KeyCode::PageUp => -PAGE_PX,
            KeyCode::End => f32::MAX,
            KeyCode::Home => f32::MIN,
            _ => 0.0,
        };
    }
    let mut way = 0.0;
    // With Select held the d-pad is the editor's chord, as in `theme::navigate`.
    for pad in pads.iter().filter(|p| !p.pressed(GamepadButton::Select)) {
        for (button, sign) in [(GamepadButton::DPadDown, 1.0), (GamepadButton::DPadUp, -1.0)] {
            if pad.just_pressed(button) {
                by += sign * STEP_PX;
            }
            if pad.pressed(button) {
                way = sign;
            }
        }
    }
    *held_s = if way == 0.0 { 0.0 } else { *held_s + time.delta_secs() };
    if *held_s > HELD_AFTER_S {
        by += way * HELD_PX_PER_S * time.delta_secs().min(0.1);
    }
    if by == 0.0 {
        return;
    }
    for (node, mut at) in &mut lists {
        let most = ((node.content_size().y - node.size().y) * node.inverse_scale_factor).max(0.0);
        at.y = (at.y + by).clamp(0.0, most);
    }
}
