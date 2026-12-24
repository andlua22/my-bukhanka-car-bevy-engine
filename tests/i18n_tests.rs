//! Both languages say everything, the fonts can draw all of it, and neither speaks the other.

use std::collections::{BTreeSet, HashMap};
use std::path::Path;

use my_golf_4_car::bukhanka::flexible_wiring::{CABLE_COUNT, cable_id};
use my_golf_4_car::bukhanka::i18n::{Arg, Lang, Loc, LocKey, Table};
use my_golf_4_car::bukhanka::shelf_items::SHELF_ITEMS;

const FONTS: [&str; 3] = ["NotoSans-Regular.ttf", "NotoSans-Bold.ttf", "NotoSansMono-Bold.ttf"];

/// Latin words that are the same in Ukrainian text: what is printed on a key or on the van, and
/// the names graphics settings go by.
const LATIN_IN_UKRAINIAN: [&str; 11] =
    ["Shift", "Ctrl", "Esc", "Tab", "Enter", "WASD", "SSAO", "TAA", "English", "Start", "Select"];

fn repo() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}

/// The `{n}` a text has, as a set.
fn holes(text: &str) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    let mut rest = text;
    while let Some(open) = rest.find('{') {
        let Some(close) = rest[open..].find('}') else { break };
        found.insert(rest[open..=open + close].to_owned());
        rest = &rest[open + close + 1..];
    }
    found
}

#[test]
fn every_key_has_its_line_in_both_languages_and_there_are_no_others() {
    for lang in Lang::ALL {
        let table = Table::of(lang);
        let missing: Vec<_> = LocKey::ALL.iter().filter(|k| !table.texts.contains_key(k.id())).collect();
        assert!(missing.is_empty(), "{lang:?} lacks {missing:?}");
        let keys: BTreeSet<_> = LocKey::ALL.iter().map(|k| k.id()).collect();
        let extra: Vec<_> = table.texts.keys().filter(|k| !keys.contains(k.as_str())).collect();
        assert!(extra.is_empty(), "{lang:?} has lines for no key: {extra:?}");
    }
}

#[test]
fn a_text_takes_the_same_fillings_in_both_languages() {
    let (uk, en) = (Table::of(Lang::Uk), Table::of(Lang::En));
    for key in LocKey::ALL {
        assert_eq!(holes(&uk.texts[key.id()]), holes(&en.texts[key.id()]), "{key:?}");
    }
}

#[test]
fn every_part_tool_terminal_wire_and_shelf_item_has_a_name_in_both() {
    let list = std::fs::read_to_string(repo().join("docs/glb_names.txt")).unwrap();
    let mut ids: BTreeSet<String> = list
        .lines()
        .filter_map(|line| line.split_whitespace().last())
        .filter(|node| ["Part_", "Tool_", "Item_", "Conn_"].iter().any(|p| node.starts_with(p)))
        .filter(|node| !node.starts_with("Part_FluidLevel_"))
        .map(str::to_owned)
        .collect();
    ids.extend((0..CABLE_COUNT).map(|i| cable_id(i).to_owned()));
    ids.extend(SHELF_ITEMS.iter().map(|item| item.label.to_owned()));
    for lang in Lang::ALL {
        let table = Table::of(lang);
        let loc = Loc::new(lang);
        // A shelf label may be its node name said plainly.
        let missing: Vec<_> = ids.iter().filter(|id| loc.name(id) == **id).collect();
        assert!(missing.is_empty(), "{lang:?} has no name for {missing:?}");
        let odd: Vec<_> = table.names.iter().filter(|(_, name)| name.trim().is_empty()).collect();
        assert!(odd.is_empty(), "{lang:?}: empty names {odd:?}");
    }
    let (uk, en) = (Table::of(Lang::Uk), Table::of(Lang::En));
    let keys = |names: &HashMap<String, String>| names.keys().cloned().collect::<BTreeSet<_>>();
    assert_eq!(keys(&uk.names), keys(&en.names));
}

#[test]
fn the_fonts_can_draw_every_character() {
    let mut chars = BTreeSet::new();
    for lang in Lang::ALL {
        let table = Table::of(lang);
        chars.extend(table.texts.values().chain(table.names.values()).flat_map(|t| t.chars()));
    }
    chars.retain(|c| !c.is_control());
    for file in FONTS {
        let bytes = std::fs::read(repo().join("assets/fonts").join(file)).unwrap();
        let font = bevy::text::Font::from_bytes(bytes);
        let mut context = bevy::text::FontCx::default();
        let faces = context.collection.register_fonts(font.data.clone(), None);
        let index = faces[0].1[0].charmap_index();
        let cmap = index.charmap(font.data.data()).unwrap();
        let missing: String = chars.iter().copied().filter(|&c| cmap.map(c).is_none_or(|g| g == 0)).collect();
        assert!(missing.is_empty(), "{file} cannot draw {missing:?}");
    }
}

#[test]
fn neither_language_speaks_the_other() {
    let (uk, en) = (Table::of(Lang::Uk), Table::of(Lang::En));
    let all = |t: &Table| t.texts.iter().chain(&t.names).map(|(k, v)| (k.clone(), v.clone())).collect::<Vec<_>>();
    for (key, text) in all(&en) {
        let cyrillic = text.chars().any(|c| ('\u{400}'..='\u{4ff}').contains(&c));
        // The language's own name is what the button that turns to it says.
        assert!(!cyrillic || key == "LanguageUkrainian", "English {key}: {text}");
    }
    for (key, mut text) in all(&uk) {
        // `{@use}` is no word: the button's name takes its place.
        for token in holes(&text) {
            text = text.replace(&token, " ");
        }
        let words = text.split(|c: char| !c.is_ascii_alphabetic()).filter(|w| w.len() > 1);
        for word in words {
            assert!(LATIN_IN_UKRAINIAN.contains(&word) || ["WD"].contains(&word), "Ukrainian {key}: {word:?} in {text:?}");
        }
    }
}

#[test]
fn every_button_a_text_names_is_known() {
    for lang in Lang::ALL {
        let table = Table::of(lang);
        let loc = Loc::new(lang);
        for (key, text) in &table.texts {
            for token in holes(text).iter().filter_map(|h| h.strip_prefix("{@")) {
                assert!(loc.hints.say(token.trim_end_matches('}')).is_some(), "{lang:?} {key}: {{@{token}");
            }
        }
    }
}

#[test]
fn a_message_is_filled_in_the_language_on_screen() {
    let (uk, en) = (Loc::new(Lang::Uk), Loc::new(Lang::En));
    let msg = LocKey::Empty.with(3_u8).with(Arg::name("Part_UMZ417_Block"));
    assert_eq!(uk.format(&msg), uk.text(LocKey::Empty));
    assert_ne!(uk.name("Part_UMZ417_Block"), en.name("Part_UMZ417_Block"));
    // An item's label finds the name of its node.
    assert_eq!(en.name("Wrench 10mm"), en.name("Tool_Wrench_10mm"));
}

fn sources(dir: &Path) -> Vec<std::path::PathBuf> {
    std::fs::read_dir(dir)
        .unwrap()
        .flat_map(|entry| {
            let path = entry.unwrap().path();
            if path.is_dir() { sources(&path) } else { vec![path] }
        })
        .filter(|path| path.extension().is_some_and(|e| e == "rs"))
        .collect()
}

/// Words on screen come from the tables: a `Text` made from a literal may hold no letter.
#[test]
fn no_text_is_written_into_the_code() {
    let files = sources(&repo().join("src/bukhanka"));
    assert!(files.len() > 40, "the sources are not where they were");
    for file in files {
        let source = std::fs::read_to_string(&file).unwrap();
        for (at, _) in source.match_indices("Text::new(\"") {
            let mut chars = source[at + "Text::new(\"".len()..].chars();
            let mut literal = String::new();
            while let Some(c) = chars.next() {
                match c {
                    '"' => break,
                    // An escape is no word, whatever letter spells it.
                    '\\' => {
                        if chars.next() == Some('u') {
                            chars.by_ref().find(|&c| c == '}');
                        }
                    }
                    c => literal.push(c),
                }
            }
            assert!(!literal.chars().any(char::is_alphabetic), "{}: Text::new({literal:?})", file.display());
        }
    }
}
