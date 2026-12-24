//! The credits are what `scripts/credits.py` wrote: they keep step with the lock file and the
//! toolchain, name every part in the licence file, and can be drawn. After a change of either, run
//! the script.

use std::path::Path;
use std::process::Command;

use my_golf_4_car::bukhanka::ui::credits::{Entry, Kind, TEXTS_FILE, entries};

fn read(path: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(path);
    std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

fn crates() -> Vec<Entry> {
    entries().filter(|e| e.kind == Kind::Crate).collect()
}

/// The name and version of every package of Cargo.lock.
fn locked() -> Vec<(String, String)> {
    let lock = read("Cargo.lock");
    let value = |line: &str, key: &str| {
        line.strip_prefix(key).and_then(|rest| rest.strip_prefix(" = \"")).map(|v| v.trim_end_matches('"').to_owned())
    };
    let mut name = None;
    lock.lines()
        .filter_map(|line| {
            name = value(line, "name").or(name.take());
            value(line, "version").zip(name.clone()).map(|(version, name)| (name, version))
        })
        .collect()
}

#[test]
fn every_line_of_the_list_is_read() {
    let lines = read("assets/credits.tsv").lines().filter(|l| !l.starts_with('#')).count();
    assert_eq!(entries().count(), lines);
    for entry in entries() {
        assert!(["L", "W", "LW"].contains(&entry.platforms) && !entry.name.is_empty(), "{entry:?}");
        // Only data whose source states none may be without a licence.
        assert!(!entry.licence.is_empty() || entry.kind == Kind::Data, "{entry:?}");
    }
}

/// A crate or a toolchain that comes in without the script being run again would be in the game and
/// not in the list: the list says what it was made from.
#[test]
fn the_list_was_made_from_this_lock_file_and_toolchain() {
    let hash = read("Cargo.lock")
        .bytes()
        .filter(|&byte| byte != b'\r')
        .fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| (hash ^ u64::from(byte)).wrapping_mul(0x100_0000_01b3));
    let rustc = Command::new("rustc").arg("--version").current_dir(env!("CARGO_MANIFEST_DIR")).output();
    let rustc = String::from_utf8(rustc.expect("rustc").stdout).expect("its version");
    let now = format!("# from Cargo.lock {hash:016x}, {}", rustc.trim());
    assert!(read("assets/credits.tsv").lines().any(|line| line == now), "run scripts/credits.py: {now}");
}

#[test]
fn the_crates_listed_are_the_ones_locked() {
    let locked = locked();
    let listed = crates();
    assert!(listed.len() > 300);
    for e in &listed {
        let there = locked.iter().any(|(name, version)| name == e.name && version == e.version);
        assert!(there, "{} {} is not in Cargo.lock: run scripts/credits.py", e.name, e.version);
    }
    // What the game asks for itself is in the list, at the version locked.
    let manifest = read("Cargo.toml");
    let asked = manifest.split("[dependencies]").nth(1).unwrap().split("\n[").next().unwrap();
    for name in asked.lines().filter_map(|l| l.split_once('=').map(|(name, _)| name.trim())) {
        assert!(listed.iter().any(|e| e.name == name), "{name} is not listed: run scripts/credits.py");
    }
}

/// Its file is `libminiz_oxide`, so a name turned to `-` finds nothing.
#[test]
fn a_crate_of_the_standard_library_with_an_underscore_is_listed() {
    assert!(entries().any(|e| e.kind == Kind::Std && e.name.starts_with("miniz_oxide ")));
}

#[test]
fn the_licence_file_names_every_part_and_says_where_mpl_source_is() {
    let texts = read(TEXTS_FILE);
    for e in entries() {
        let name = if e.kind == Kind::Crate { format!("{} {}:", e.name, e.version) } else { e.name.to_owned() };
        assert!(texts.contains(&name), "{name} is not in {TEXTS_FILE}");
    }
    let mpl: Vec<_> = crates().into_iter().filter(|e| e.licence == "MPL-2.0").collect();
    assert!(!mpl.is_empty());
    for e in mpl {
        assert!(texts.contains(&format!("https://crates.io/crates/{}/{}\n", e.name, e.version)), "{}", e.name);
    }
    for words in [
        "SIL OPEN FONT LICENSE",
        "UNICODE LICENSE V3",
        "Mozilla Public License Version 2.0",
        "Copyright (c) 2026 Nilbong",
        // bevy_mikktspace's Zlib part, which is in no licence file of its package.
        "Copyright (C) 2011 by Morten S. Mikkelsen",
    ] {
        assert!(texts.contains(words), "no {words:?}");
    }
}

#[test]
fn the_fonts_beside_the_game_have_their_licence_beside_them() {
    let licence = read("assets/fonts/OFL.txt");
    assert!(licence.contains("The Noto Project Authors") && licence.contains("SIL OPEN FONT LICENSE Version 1.1"));
}

#[test]
fn the_screen_can_draw_the_whole_list() {
    let text: String = entries().flat_map(|e| [e.name, e.version, e.licence, e.detail]).collect();
    for file in ["NotoSans-Regular.ttf", "NotoSans-Bold.ttf"] {
        let bytes = std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/fonts").join(file)).unwrap();
        let font = bevy::text::Font::from_bytes(bytes);
        let mut context = bevy::text::FontCx::default();
        let faces = context.collection.register_fonts(font.data.clone(), None);
        let index = faces[0].1[0].charmap_index();
        let cmap = index.charmap(font.data.data()).unwrap();
        let missing: String = text.chars().filter(|&c| cmap.map(c).is_none_or(|g| g == 0)).collect();
        assert!(missing.is_empty(), "{file} cannot draw {missing:?}");
    }
}
