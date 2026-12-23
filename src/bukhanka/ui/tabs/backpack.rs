//! What the player has on him: the slots of the backpack he wears and what each hand holds. There
//! is no list of things beyond what is physically there.

use bevy::ecs::system::SystemParam;
use bevy::picking::Pickable;
use bevy::prelude::*;

use super::{bar, card, row};
use crate::bukhanka::fluids::FluidContainer;
use crate::bukhanka::gearbox_sim::PartCondition;
use crate::bukhanka::hands::{CarryClass, TWO_HANDS_KG, carry, move_factor};
use crate::bukhanka::i18n::{LocKey, Msg};
use crate::bukhanka::inventory::{HandsState, PhysicalItem, StorageContainer, item_name};
use crate::bukhanka::storage::Stowed;
use crate::bukhanka::ui::overlay::{FillPage, Page, Tab};
use crate::bukhanka::ui::theme::{ALERT, AMBER, BORDER, Fonts, GAP, MUTED, RADIUS, SAGE, TEXT, bold, text};

/// Past this the load is told in amber, as on the HUD.
const HEAVY_KG: f32 = 30.0;

/// One thing as the tab tells it.
#[derive(Debug, Clone, PartialEq)]
struct Thing {
    name: Msg,
    /// Weight and volume, and then whatever else is known of it.
    lines: Vec<Msg>,
}

#[derive(SystemParam)]
struct Game<'w, 's> {
    hands: Res<'w, HandsState>,
    items: Query<'w, 's, &'static PhysicalItem>,
    details: Query<'w, 's, (Option<&'static PartCondition>, Option<&'static FluidContainer>)>,
    stores: Query<'w, 's, &'static StorageContainer>,
    stowed: Query<'w, 's, &'static Stowed>,
}

impl Game<'_, '_> {
    fn thing(&self, entity: Entity) -> Option<Thing> {
        let item = self.items.get(entity).ok()?;
        let size = LocKey::PackItem.with(format!("{:.1}", item.weight_kg)).with(format!("{:.1}", item.volume_l));
        let mut lines = vec![size];
        if let Ok((condition, fluid)) = self.details.get(entity) {
            if let Some(part) = condition {
                lines.push(LocKey::PackCondition.with(part.pct()));
            }
            if let Some(can) = fluid {
                let msg = LocKey::PackFluid.with(can.kind.key());
                lines.push(msg.with(format!("{:.1}", can.liters)).with(format!("{:.1}", can.max_liters)));
            }
        }
        Some(Thing { name: LocKey::Plain.with(item_name(&item.label)), lines })
    }

    /// The worn pack: what lies in each of its slots, and anything in it that has none.
    fn slots(&self, pack: &StorageContainer) -> (Vec<Option<Thing>>, Vec<Thing>) {
        let mut slots = vec![None; pack.slots.len()];
        let mut loose = Vec::new();
        for &entity in &pack.stored_items {
            let Some(thing) = self.thing(entity) else { continue };
            match self.stowed.get(entity).ok().and_then(|at| slots.get_mut(at.slot)) {
                Some(slot) if slot.is_none() => *slot = Some(thing),
                _ => loose.push(thing),
            }
        }
        (slots, loose)
    }
}

pub struct BackpackPlugin;

impl Plugin for BackpackPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, fill.in_set(FillPage));
    }
}

fn fill(mut commands: Commands, pages: Query<(Entity, &Page), Added<Page>>, game: Game, fonts: Res<Fonts>) {
    let Some((page, _)) = pages.iter().find(|(_, page)| page.0 == Tab::Backpack) else { return };
    commands.entity(page).with_children(|page| {
        pack_card(page, &fonts, &game);
        hands_card(page, &fonts, &game);
    });
}

fn share_colour(share: f32) -> Color {
    if share > 1.0 {
        ALERT
    } else if share > 0.85 {
        AMBER
    } else {
        SAGE
    }
}

fn pack_card(page: &mut ChildSpawnerCommands, fonts: &Fonts, game: &Game) {
    let node = Node { flex_grow: 1.8, flex_basis: px(0), min_width: px(0), ..default() };
    card(page, fonts, LocKey::PackTitle, node).with_children(|card| {
        let Some(pack) = game.hands.worn_backpack.and_then(|bag| game.stores.get(bag).ok()) else {
            card.spawn(text(fonts, LocKey::PackNone, 14.0, TEXT));
            return;
        };
        for (key, now, max) in [
            (LocKey::PackWeight, pack.current_kg(&game.items), pack.max_kg),
            (LocKey::PackVolume, pack.current_volume(&game.items), pack.max_volume_l),
        ] {
            let share = now / max.max(0.1);
            let msg = key.with(format!("{now:.1}")).with(format!("{max:.0}"));
            card.spawn(text(fonts, msg, 13.0, TEXT));
            card.spawn(bar(share, share_colour(share)));
        }
        let (slots, loose) = game.slots(pack);
        let grid = Node { flex_wrap: FlexWrap::Wrap, column_gap: px(6), row_gap: px(6), ..default() };
        card.spawn((grid, Pickable::IGNORE)).with_children(|grid| {
            for slot in slots.iter().map(Option::as_ref).chain(loose.iter().map(Some)) {
                let cell = Node {
                    width: percent(19),
                    min_height: px(104),
                    flex_direction: FlexDirection::Column,
                    padding: UiRect::all(px(6)),
                    row_gap: px(3),
                    border: UiRect::all(px(1)),
                    border_radius: BorderRadius::all(px(RADIUS)),
                    ..default()
                };
                let edge = if slot.is_some() { SAGE } else { BORDER };
                grid.spawn((cell, BorderColor::all(edge), Pickable::IGNORE)).with_children(|cell| match slot {
                    Some(thing) => told(cell, fonts, thing),
                    None => {
                        cell.spawn(text(fonts, LocKey::HudHandEmpty, 11.0, MUTED));
                    }
                });
            }
        });
    });
}

fn told(parent: &mut ChildSpawnerCommands, fonts: &Fonts, thing: &Thing) {
    parent.spawn(bold(fonts, thing.name.clone(), 12.0, TEXT));
    for line in &thing.lines {
        parent.spawn(text(fonts, line.clone(), 11.0, MUTED));
    }
}

fn hands_card(page: &mut ChildSpawnerCommands, fonts: &Fonts, game: &Game) {
    let hands = &*game.hands;
    let held = |e: Option<Entity>| e.and_then(|e| game.thing(e));
    let both = hands
        .main_hand
        .and_then(|e| game.items.get(e).ok())
        .is_some_and(|item| carry(item.weight_kg) != CarryClass::OneHand);
    let sides = if let Some(thing) = held(hands.dragging) {
        vec![(LocKey::HandsDragging, Some(thing))]
    } else if both {
        vec![(LocKey::HandsBoth, held(hands.main_hand))]
    } else {
        vec![(LocKey::HandsRight, held(hands.main_hand)), (LocKey::HandsLeft, held(hands.off_hand))]
    };
    let node = Node { flex_grow: 1.0, flex_basis: px(0), min_width: px(0), ..default() };
    card(page, fonts, LocKey::HandsTitle, node).with_children(|card| {
        for (name, thing) in &sides {
            let block = Node {
                flex_direction: FlexDirection::Column,
                row_gap: px(3),
                padding: UiRect::bottom(px(GAP)),
                border: UiRect::bottom(px(1)),
                ..default()
            };
            card.spawn((block, BorderColor::all(BORDER), Pickable::IGNORE)).with_children(|block| {
                block.spawn(text(fonts, *name, 12.0, AMBER));
                match thing {
                    Some(thing) => told(block, fonts, thing),
                    None => {
                        block.spawn(text(fonts, LocKey::HudHandEmpty, 12.0, MUTED));
                    }
                }
            });
        }
        let kg = hands.carried_weight_kg;
        let colour = if kg > HEAVY_KG { AMBER } else { SAGE };
        let load = LocKey::HudCarry.with(format!("{kg:.1}")).with(format!("{TWO_HANDS_KG:.0}"));
        card.spawn(text(fonts, load, 13.0, TEXT));
        card.spawn(bar(kg / TWO_HANDS_KG, colour));
        let speed = move_factor(hands.held_kg, kg, hands.dragging.is_some(), false, false);
        let percent = LocKey::HudPercent.with(format!("{:.0}", speed * 100.0));
        card.spawn(row(fonts, LocKey::HandsSpeed, percent, TEXT));
        card.spawn(text(fonts, LocKey::HandsKeys, 11.0, MUTED));
    });
}
