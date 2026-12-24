//! The book in the glovebox: the order things come apart in, taken from the rules the hands obey,
//! the wrench for each head, the keys and a few words of advice.

use bevy::picking::Pickable;
use bevy::prelude::*;

use super::{card, column, row, scrolling};
use crate::bukhanka::assets::{BoltSocket, BukhankaRegistry, ENCLOSED_ENGINE_PARTS, parse_wrench_mm};
use crate::bukhanka::gearbox_sim::{BLOCK_BOLTS, ENGINE_BLOCK, STRIP_ORDER, engine_list};
use crate::bukhanka::hands::{ONE_HAND_KG, TWO_HANDS_KG};
use crate::bukhanka::i18n::{Arg, LocKey, Msg};
use crate::bukhanka::jacks::MAX_JACK_SLOPE;
use crate::bukhanka::ui::overlay::{FillPage, Page, Tab};
use crate::bukhanka::ui::theme::{AMBER, Fonts, GAP, MUTED, TEXT, text};

/// How high a corner must be jacked before an axle will come out from under it, cm.
const AXLE_DROP_CM: u8 = 8;

/// The bolts that hold a cover of the gearbox to its case, by the name their sockets share.
const COVER_BOLTS: [(&str, &str); 2] =
    [("Part_Drive_Gearbox_TopCover", "GBTop"), ("Part_Drive_Gearbox_FrontRetainer", "GBRet")];

pub struct ManualPlugin;

impl Plugin for ManualPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, fill.in_set(FillPage));
    }
}

/// How many fasteners the van has whose names hold one of `marks`, and the wrench for them.
fn counted<'a>(marks: &[&str], bolts: impl Iterator<Item = &'a BoltSocket>) -> (usize, u8) {
    bolts
        .filter(|b| marks.iter().any(|m| b.name.contains(m)))
        .fold((0, 0), |(n, _), b| (n + 1, b.wrench_mm))
}

/// The gearbox from the outside in, one line to a step.
fn gearbox_steps<'a>(bolts: impl Iterator<Item = &'a BoltSocket> + Clone) -> Vec<Msg> {
    STRIP_ORDER
        .iter()
        .enumerate()
        .map(|(step, parts)| {
            let mut what: Arg = Arg::List(parts.iter().map(|&p| Arg::name(p)).collect());
            if let Some((_, mark)) = COVER_BOLTS.iter().find(|(part, _)| parts.contains(part)) {
                let (n, mm) = counted(&[mark], bolts.clone());
                if n > 0 {
                    what = LocKey::ManualWithBolts.with(what).with(n).with(mm).into();
                }
            }
            LocKey::ManualStep.with(step + 1).with(what)
        })
        .collect()
}

/// What is shut inside what: one line to each set of covers.
fn hidden_parts() -> Vec<Msg> {
    let mut groups: Vec<(&[&str], Vec<&str>)> = Vec::new();
    for &(part, covers) in ENCLOSED_ENGINE_PARTS {
        match groups.iter_mut().find(|(c, _)| *c == covers) {
            Some((_, parts)) => parts.push(part),
            None => groups.push((covers, vec![part])),
        }
    }
    groups
        .into_iter()
        .map(|(covers, parts)| {
            let key = if covers.len() > 1 { LocKey::ManualBehindOne } else { LocKey::ManualBehind };
            key.with(engine_list(&parts)).with(Arg::List(covers.iter().map(|&c| Arg::name(c)).collect()))
        })
        .collect()
}

/// One paragraph.
fn line(parent: &mut ChildSpawnerCommands, fonts: &Fonts, msg: impl Into<Msg>, color: Color) {
    parent.spawn(text(fonts, msg, 12.0, color));
}

/// A card as tall as what is on it, under a title.
fn chapter(
    parent: &mut ChildSpawnerCommands,
    fonts: &Fonts,
    title: LocKey,
    fill: impl FnOnce(&mut ChildSpawnerCommands),
) {
    card(parent, fonts, title, Node { flex_shrink: 0.0, ..default() }).with_children(fill);
}

fn name(id: &str) -> Arg {
    Arg::name(id)
}

fn fill(
    mut commands: Commands,
    pages: Query<(Entity, &Page), Added<Page>>,
    fonts: Res<Fonts>,
    registry: Res<BukhankaRegistry>,
    bolts: Query<&BoltSocket>,
) {
    for (page, &Page(tab)) in &pages {
        if tab != Tab::Manual {
            continue;
        }
        // Only the sockets of the van itself, not the drain plug's or a spare part's twins.
        let van = registry.sockets_by_name.values().filter_map(|&e| bolts.get(e).ok());
        commands.entity(page).with_children(|page| {
            scrolling(page, |list| {
                let row = Node { column_gap: px(GAP), flex_shrink: 0.0, ..default() };
                list.spawn((row, Pickable::IGNORE)).with_children(|three| {
                    three.spawn(column(percent(33.3))).with_children(|col| workshop(col, &fonts, van.clone()));
                    three.spawn(column(percent(33.3))).with_children(|col| wheels_and_tools(col, &fonts));
                    three.spawn(column(percent(33.3))).with_children(|col| keys(col, &fonts));
                });
            });
        });
    }
}

fn workshop<'a>(
    col: &mut ChildSpawnerCommands,
    fonts: &Fonts,
    bolts: impl Iterator<Item = &'a BoltSocket> + Clone,
) {
    chapter(col, fonts, LocKey::ManualGearbox, |card| {
        for step in gearbox_steps(bolts.clone()) {
            line(card, fonts, step, TEXT);
        }
        let throwout = LocKey::ManualBehind.with(name("Part_Drive_ThrowoutBearing"));
        line(card, fonts, throwout.with(name("Part_Drive_Bellhousing")), TEXT);
        line(card, fonts, LocKey::ManualRefit, MUTED);
    });
    chapter(col, fonts, LocKey::ManualEngine, |card| {
        for hidden in hidden_parts() {
            line(card, fonts, hidden, TEXT);
        }
        let air = ["Wingnut", "Lid", "Element", "Base"].map(|p| name(&format!("Part_UMZ417_AirFilter_{p}")));
        line(card, fonts, LocKey::ManualAirFilter.with(Arg::List(air.into())), TEXT);
        let oil = LocKey::ManualOilFilter.with(name("Part_UMZ417_OilFilter_Cartridge"));
        line(card, fonts, oil.with(name("Part_UMZ417_OilFilterHousing")), TEXT);
        let (held, _) = counted(&BLOCK_BOLTS, bolts.clone());
        line(card, fonts, LocKey::ManualBlock.with(name(ENGINE_BLOCK)).with(held), TEXT);
        line(card, fonts, LocKey::ManualBlockFirst, MUTED);
    });
}

fn wheels_and_tools(col: &mut ChildSpawnerCommands, fonts: &Fonts) {
    chapter(col, fonts, LocKey::ManualWheels, |card| {
        let slope = format!("{:.0}", MAX_JACK_SLOPE.to_degrees());
        line(card, fonts, LocKey::ManualJacking.with(slope), TEXT);
        line(card, fonts, LocKey::ManualLugs, TEXT);
        line(card, fonts, LocKey::ManualTyreOff, TEXT);
        line(card, fonts, LocKey::ManualAxle.with(AXLE_DROP_CM), TEXT);
        line(card, fonts, LocKey::ManualLooseFirst, MUTED);
    });
    chapter(col, fonts, LocKey::ManualWrenches, |card| {
        let mm = |thread: &str| LocKey::HudMillimetres.with(parse_wrench_mm(thread));
        for thread in ["M6", "M8", "M10", "M12"] {
            card.spawn(row(fonts, LocKey::ManualBolt.with(thread), mm(thread), AMBER));
        }
        card.spawn(row(fonts, LocKey::ManualUBolts, mm("UBolt"), AMBER));
        // Only the cross wrench fits them, so their size stands with their name.
        for (what, tool) in [
            (LocKey::ManualWheelNuts.with(parse_wrench_mm("Lug")), "Tool_LugWrench_Cross"),
            (LocKey::ManualClamps.into(), "Tool_Screwdriver_Flat"),
            (LocKey::ManualGlass.into(), "Tool_Screwdriver_Flat"),
            (LocKey::ManualPlugs.into(), "Tool_SparkPlugWrench"),
            (LocKey::ManualFilter.into(), "Tool_OilFilterWrench"),
        ] {
            card.spawn(row(fonts, what, LocKey::Plain.with(name(tool)), TEXT));
        }
    });
    chapter(col, fonts, LocKey::ManualTips, |card| {
        line(card, fonts, LocKey::TipChoke, TEXT);
        line(card, fonts, LocKey::TipOil, TEXT);
        line(card, fonts, LocKey::TipHeat, TEXT);
        line(card, fonts, LocKey::TipFlat, TEXT);
        let loads = LocKey::TipLoads.with(format!("{ONE_HAND_KG:.0}")).with(format!("{TWO_HANDS_KG:.0}"));
        line(card, fonts, loads, TEXT);
    });
}

/// A text with `{@..}` in it, which reads as the button bound just now.
fn printed(key: &str) -> Msg {
    LocKey::Plain.with(key)
}

fn held(key: &str) -> Msg {
    LocKey::KeyHeld.with(printed(key))
}

fn keys(col: &mut ChildSpawnerCommands, fonts: &Fonts) {
    let on_foot: [(LocKey, Msg); 18] = [
        (LocKey::ActWalk, printed("{@move}")),
        (LocKey::ActRun, printed("{@run.1}")),
        (LocKey::ActCrouch, printed("{@crouch}")),
        (LocKey::ActJump, printed("{@jump}")),
        (LocKey::ActLook, printed("{@look}")),
        (LocKey::ActCloser, held("{@zoom.foot}")),
        (LocKey::ActUse, printed("{@use.foot}")),
        (LocKey::ActTurn, held("{@use.foot}, {@pour.1}")),
        (LocKey::ActLoosen, LocKey::KeyWithShift.with(printed("{@loosen.1}"))),
        (LocKey::ActPour, held("{@pour}")),
        (LocKey::ActDrop, printed("{@drop}")),
        (LocKey::ActToss, printed("{@modifier.1}+{@drop}")),
        (LocKey::ActPack, printed("{@pack}")),
        (LocKey::ActBackpack, printed("{@backpack}")),
        (LocKey::ActJack, LocKey::KeyPair.with(printed("{@jack}")).with(printed("{@modifier.1}+{@jack}"))),
        (LocKey::ActSocket, printed("{@socketoff}")),
        (LocKey::ActTakeOff, printed("{@modifier.1}+{@use.foot.1}")),
        (LocKey::ActLights, printed("{@lights}")),
    ];
    let at_the_wheel: [(LocKey, Msg); 14] = [
        (LocKey::ActGas, printed("{@gas}")),
        (LocKey::ActBrake, printed("{@brake}")),
        (LocKey::ActSteer, printed("{@steer}")),
        (LocKey::ActClutch, printed("{@clutch}")),
        (LocKey::ActGears, LocKey::KeyPair.with(printed("{@gearup}")).with(printed("{@geardown}"))),
        (LocKey::ActIgnition, printed("{@ignition}")),
        (LocKey::ActStarter, held("{@starter}")),
        (LocKey::ActDriveMode, printed("{@drivemode}")),
        (LocKey::ActTank, printed("{@tank}")),
        (LocKey::ActHandbrake, printed("{@handbrake}")),
        (LocKey::ActChoke, held("{@chokeout}, {@chokein}")),
        (LocKey::ActLights, printed("{@lights}")),
        (LocKey::ActCabSwitches, printed("{@cabuse}")),
        (LocKey::ActGetOut, printed("{@cabexit}")),
    ];
    let screens: [(LocKey, Msg); 4] = [
        (LocKey::ActTabs, printed("{@menu}")),
        (LocKey::MenuSettings, printed("{@settings}")),
        (LocKey::ActScroll, printed("{@scroll}")),
        (LocKey::ActEditor, printed("{@editor}")),
    ];
    for (title, list) in [
        (LocKey::ManualKeysFoot, &on_foot[..]),
        (LocKey::ManualKeysCab, &at_the_wheel[..]),
        (LocKey::ManualKeysScreens, &screens[..]),
    ] {
        chapter(col, fonts, title, |card| {
            for (does, key) in list {
                card.spawn(row(fonts, *does, key.clone(), AMBER));
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bukhanka::gearbox_sim::{GEARBOX_PARTS, install_blocker};
    use crate::bukhanka::i18n::{Lang, Loc};

    #[test]
    fn the_gearbox_chapter_names_every_part_in_an_order_the_hands_accept() {
        let loc = Loc::new(Lang::En);
        let steps: Vec<String> = gearbox_steps(std::iter::empty()).iter().map(|m| loc.format(m)).collect();
        for &part in GEARBOX_PARTS {
            // The release bearing has its own line, under the steps.
            let listed = steps.iter().any(|s| s.contains(&loc.name(part)));
            assert_eq!(listed, part != "Part_Drive_ThrowoutBearing", "{part}");
        }
        // Stripped in the order written and refitted backwards, nothing is in the way.
        let mut off: Vec<&str> = Vec::new();
        for part in STRIP_ORDER.iter().copied().flatten() {
            off.push(part);
        }
        while let Some(part) = off.pop() {
            let blocked = install_blocker(part, |n| Some(!off.contains(&n) && n != part));
            assert!(blocked.is_none(), "{part}: {}", loc.format(&blocked.unwrap_or_default()));
        }
    }

    #[test]
    fn the_engine_lines_group_what_shares_its_covers() {
        let loc = Loc::new(Lang::En);
        let lines: Vec<String> = hidden_parts().iter().map(|m| loc.format(m)).collect();
        let pistons = lines.iter().filter(|l| l.contains("4")).count();
        assert!(lines.len() >= 6 && pistons >= 2, "{lines:#?}");
    }
}
