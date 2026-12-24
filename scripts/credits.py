#!/usr/bin/env python3
"""Says whose work is in the game, and under what terms.

Run from anywhere, after any change of Cargo.lock or of the toolchain:

    python3 -I scripts/credits.py

It writes, from `cargo tree` and `cargo metadata`, the crate packages in the registry, the Rust
toolchain and scripts/license_texts:

    assets/credits.tsv               what the Credits screen lists
    assets/THIRD_PARTY_LICENSES.txt  every licence text, to be shipped with the game
    assets/fonts/OFL.txt             the licence of the fonts beside it

No text is composed here: each is a copy of a file, or of a header within one. The script stops
where it meets something it has no text or no rule for. It needs the toolchain's `rust-src`.
"""

import html
import json
import re
import struct
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
TEXTS = ROOT / "scripts" / "license_texts"
TARGETS = {"L": "x86_64-unknown-linux-gnu", "W": "x86_64-pc-windows-msvc"}
LICENCE_FILE = re.compile(r"(?i)^(licen[cs]e|copying|copyright|notice|unlicense)([-._].*)?$")
# Crates whose sources take in a font or an image by `include_bytes!`, and what that is.
TAKES_IN_FILES = {
    "ab_glyph": "documentation examples",
    "owned_ttf_parser": "tests",
    "image": "tests",
    "ktx2": "tests",
    "bevy_text": "Fira Mono, listed below",
    "sctk-adwaita": "Cantarell, listed below",
    "bevy_core_pipeline": "tone mapping tables, listed below",
    "bevy_pbr": "tables behind features that are off, checked below",
}
# The crates of the standard library that are not of its own tree, as far as a program links them.
# `getopts` serves the test harness and `rustc-literal-escaper` the compiler's macros.
STD_NOT_LINKED = {"getopts", "rustc-literal-escaper"}
# Words that a licence's text holds, for the packages that need several licences at once: each part
# of such a list must be among the texts given.
WORDS_OF = {
    "Apache-2.0": "Apache License",
    "MIT": "Permission is hereby granted, free of charge",
    "Unicode-3.0": "UNICODE LICENSE V3",
    "Zlib": "This software is provided 'as-is'",
}


def stop(why):
    sys.exit(f"credits.py: {why}")


def run(*command):
    done = subprocess.run(command, cwd=ROOT, capture_output=True, text=True)
    if done.returncode:
        stop(f"{' '.join(command)}\n{done.stderr}")
    return done.stdout


def read(path):
    if not path.is_file():
        stop(f"there is no {path}")
    text = path.read_text(encoding="utf-8-sig", errors="replace")
    return "\n".join(line.rstrip() for line in text.replace("\r\n", "\n").split("\n")).strip("\n")


def section(source, heading):
    """One part of a crate's `//!` documentation, from its heading to the next."""
    lines = [line.removeprefix("//!").removeprefix(" ") for line in source.split("\n") if line.startswith("//!")]
    if heading not in lines:
        stop(f"there is no {heading!r} in the documentation")
    start = lines.index(heading)
    end = next((i for i in range(start + 1, len(lines)) if lines[i].startswith("# ")), len(lines))
    return "\n".join(lines[start:end]).strip("\n")


def linked(target):
    """What is compiled into the game on this target: no build scripts' or macros' needs."""
    out = run("cargo", "tree", "--locked", "-e", "no-dev,no-build,no-proc-macro", "--target", target,
              "--prefix", "none", "-f", "{p}|{f}")
    crates = {}
    for line in out.splitlines():
        package, _, features = line.removesuffix(" (*)").partition("|")
        name, version = package.split()[:2]
        crates[(name, version.removeprefix("v"))] = set(features.split(","))
    return crates


def either(expression):
    """One spelling for a plain choice of licences."""
    if not expression:
        return expression
    if " AND " in expression or " WITH " in expression or "(" in expression:
        return expression
    return " OR ".join(sorted(re.split(r" OR |\s*/\s*", expression)))


def required(expression):
    """The parts of an `AND` list, each as the licences that serve for it."""
    parts, depth, part = [], 0, []
    for word in expression.split():
        depth += word.count("(") - word.count(")")
        if word == "AND" and not depth:
            parts.append(part)
            part = []
        else:
            part.append(word.strip("()"))
    parts.append(part)
    return [[word for word in part if word != "OR"] for part in parts] if len(parts) > 1 else []


def licence_files(folder, named):
    found = {p for p in folder.iterdir() if p.is_file() and LICENCE_FILE.match(p.name)}
    for sub in folder.iterdir():
        if sub.is_dir() and sub.name.lower() in ("licenses", "licences"):
            found |= {p for p in sub.rglob("*") if p.is_file()}
    if named:
        found.add((folder / named).resolve())
    return sorted(found)


def font_copyright(path):
    """Name 0 of a TrueType file, up to where the licence is spoken of."""
    data = path.read_bytes()
    for i in range(struct.unpack(">H", data[4:6])[0]):
        tag, _, at, _ = struct.unpack(">4sIII", data[12 + 16 * i:28 + 16 * i])
        if tag != b"name":
            continue
        _, count, strings = struct.unpack(">HHH", data[at:at + 6])
        for j in range(count):
            platform, _, _, name, length, offset = struct.unpack(">6H", data[at + 6 + 12 * j:at + 18 + 12 * j])
            if platform == 3 and name == 0:
                text = data[at + strings + offset:at + strings + offset + length].decode("utf-16-be")
                return " ".join(text.split("This Font Software")[0].split())
    stop(f"{path.name} names no copyright")


def wayland_notices(folder):
    """The <copyright> block of every protocol definition a package carries."""
    notices = {}
    for xml in sorted(folder.rglob("*.xml")):
        if "test" in xml.parts[len(folder.parts)]:
            continue
        for block in re.findall(r"<copyright>(.*?)</copyright>", xml.read_text(encoding="utf-8"), re.S):
            block = block.replace("<![CDATA[", "").replace("]]>", "")
            lines = [line.strip() for line in html.unescape(block).strip().split("\n")]
            notices.setdefault("\n".join(lines), []).append(xml.name)
    return "\n\n".join(f"In {', '.join(sorted(set(files)))}:\n\n{text}" for text, files in notices.items())


class Texts:
    """Licence texts, each once, with who it is for."""

    def __init__(self):
        self.users = {}

    def add(self, user, label, text):
        # The same words with other line breaks are one text, given once.
        same = " ".join(text.split())
        number, _, users = self.users.setdefault(same, (len(self.users) + 1, text, []))
        entry = f"{user} ({label})"
        if entry not in users:
            users.append(entry)
        return number


def main():
    trees = {mark: linked(target) for mark, target in TARGETS.items()}
    metadata = json.loads(run("cargo", "metadata", "--locked", "--format-version", "1"))
    packages = {(p["name"], p["version"]): p for p in metadata["packages"]}
    game = metadata["resolve"]["root"]

    def marks(key):
        return "".join(mark for mark, tree in trees.items() if key in tree)

    def features(name):
        return set().union(*(f for tree in trees.values() for (n, _), f in tree.items() if n == name), set())

    def folder_of(name):
        keys = sorted(k for tree in trees.values() for k in tree if k[0] == name)
        if not keys:
            return None
        return Path(packages[keys[-1]]["manifest_path"]).parent, marks(keys[-1])

    sysroot = Path(run("rustc", "--print", "sysroot").strip())
    toolchain = sysroot / "share" / "doc" / "rust"

    def standard(spdx):
        return read(toolchain / "licenses" / f"{spdx}.txt")

    texts = Texts()
    rows = []  # for the screen
    index = []  # for the head of the licence file
    crates = sorted({k for tree in trees.values() for k in tree})
    crates = [k for k in crates if packages[k]["id"] != game]
    mpl = []
    for key in crates:
        package = packages[key]
        name, version = key
        folder = Path(package["manifest_path"]).parent
        licence = either(package["license"])
        if not licence and not package["license_file"]:
            stop(f"{name} {version} states no licence")
        own = [(path.name, read(path)) for path in licence_files(folder, package["license_file"])]
        if name == "bevy_mikktspace":
            own.append(("header of src/lib.rs", section(read(folder / "src" / "lib.rs"), "# Copyright")))
        numbers = [texts.add(f"{name} {version}", label, text) for label, text in own]
        if not numbers:
            if "Apache-2.0" in licence:
                numbers = [texts.add(f"{name} {version}", "no licence file in the package: the standard "
                                     "text of Apache-2.0, which it offers", standard("Apache-2.0"))]
            elif name == "taffy":
                numbers = [texts.add(f"{name} {version}", "no licence file in the package: its repository's",
                                     read(TEXTS / "taffy-LICENSE.txt"))]
            else:
                stop(f"{name} {version} ({licence}) has no licence file and there is no rule for it")
        given = " ".join(" ".join(text.split()) for _, text in own)
        for choice in required(licence or ""):
            if not any(one in WORDS_OF and WORDS_OF[one] in given for one in choice):
                stop(f"{name} {version} ({licence}): no text of {' or '.join(choice)} is among its files")
        authors = ", ".join(package["authors"])
        rows.append(("crate", marks(key), name, version, licence or "see its file"))
        index.append((f"{name} {version}", licence, numbers, authors))
        if licence == "MPL-2.0":
            mpl.append((name, version))
        # Fonts and tables a crate takes into the program would want their own entry.
        for source in (folder / "src").rglob("*.rs"):
            taken = re.search(r'include_bytes!\([^)]*\.(ttf|otf|woff2?|ktx2|dds|png|jpg)"',
                              source.read_text(encoding="utf-8", errors="replace"))
            if taken and name not in TAKES_IN_FILES:
                stop(f"{name} takes in a .{taken.group(1)} ({source}): say here what it is")

    off = {"bluenoise_texture", "area_light_luts", "dfg_lut"} & features("bevy_pbr")
    if off:
        stop(f"bevy_pbr now takes in the tables of {off}: give their licences")

    def component(kind, mark, name, licence, detail, texts_of):
        numbers = [texts.add(name, label, text) for label, text in texts_of]
        rows.append((kind, mark, name, licence, detail))
        index.append((name, licence or "no licence found at the source", numbers, detail))

    # Fonts.
    noto = ("OFL.txt of the Noto project", read(TEXTS / "noto-OFL.txt"))
    for file, name in [("NotoSans-Regular.ttf", "Noto Sans Regular"), ("NotoSans-Bold.ttf", "Noto Sans Bold"),
                       ("NotoSansMono-Bold.ttf", "Noto Sans Mono Bold")]:
        component("font", "LW", name, "OFL-1.1", font_copyright(ROOT / "assets" / "fonts" / file), [noto])
    if "default_font" in features("bevy_text"):
        folder, mark = folder_of("bevy_text")
        component("font", mark, "Fira Mono", "OFL-1.1",
                  "Digitized data copyright © 2012-2015, The Mozilla Foundation and Telefonica S.A.",
                  [("LICENSE of the Fira project", read(TEXTS / "fira-LICENSE.txt"))])
    if "ab_glyph" in features("sctk-adwaita"):
        folder, mark = folder_of("sctk-adwaita")
        copyright_ = font_copyright(folder / "src" / "title" / "Cantarell-Regular.ttf")
        component("font", mark, "Cantarell Regular", "OFL-1.1", copyright_,
                  [("the font's copyright, from the file", copyright_), ("SIL OFL 1.1", standard("OFL-1.1"))])

    # Data and borrowed code within the crates. The screen shows these names in every language, so
    # they are proper names with no words of description.
    def within(crate, name, licence, source, texts_of):
        found = folder_of(crate)
        if found:
            folder, mark = found
            component("data", mark, name, licence, source, texts_of(folder))

    if "tonemapping_luts" in features("bevy_core_pipeline"):
        info = lambda f: [("how Bevy made it", read(f / "src" / "tonemapping" / "luts" / "info.txt"))]
        within("bevy_core_pipeline", "AgX", "", "github.com/MrLixm/AgXc", info)
        within("bevy_core_pipeline", "Blender Filmic", "", "blender.org", info)
        within("bevy_core_pipeline", "tony-mc-mapface", "Apache-2.0 OR MIT",
               "github.com/h3r2tic/tony-mc-mapface",
               lambda _: [("LICENSE-MIT", read(TEXTS / "tony-mc-mapface-MIT.txt")),
                          ("LICENSE-APACHE", read(TEXTS / "tony-mc-mapface-APACHE.txt"))])
    if "smaa_luts" in features("bevy_anti_alias"):
        within("bevy_anti_alias", "SMAA", "MIT", "github.com/iryoku/smaa",
               lambda _: [("LICENSE.txt of SMAA", read(TEXTS / "smaa-LICENSE.txt"))])
    within("gilrs", "SDL_GameControllerDB", "Zlib", "github.com/mdqinc/SDL_GameControllerDB",
           lambda f: [("LICENSE", read(f / "SDL_GameControllerDB" / "LICENSE"))])
    within("read-fonts", "Adobe Glyph List", "BSD-3-Clause", "github.com/adobe-type-tools/agl-aglfn",
           lambda f: [("header of glyphlist.txt", "\n".join(
               line for line in read(f / "data" / "glyphlist.txt").split("\n") if line.startswith("#")))])
    within("accesskit", "Chromium (AccessKit)", "BSD-3-Clause", "github.com/AccessKit/accesskit",
           lambda _: [("LICENSE.chromium", read(TEXTS / "accesskit-chromium.txt"))])
    within("regex-syntax", "Unicode (regex-syntax)", "Unicode-DFS-2016", "unicode.org",
           lambda f: [("LICENSE-UNICODE", read(f / "src" / "unicode_tables" / "LICENSE-UNICODE"))])
    within("tracing-core", "spin (tracing-core)", "MIT", "spin-rs",
           lambda f: [("LICENSE", read(f / "src" / "spin" / "LICENSE"))])
    for crate, name, licence, source in [
        ("wayland-client", "Wayland", "MIT", "wayland.freedesktop.org"),
        ("wayland-protocols", "wayland-protocols", "MIT AND HPND-sell-variant",
         "gitlab.freedesktop.org/wayland/wayland-protocols"),
        ("wayland-protocols-wlr", "wlr-protocols", "MIT AND HPND-sell-variant",
         "gitlab.freedesktop.org/wlroots/wlr-protocols"),
        ("wayland-protocols-plasma", "plasma-wayland-protocols", "LGPL-2.1-or-later",
         "github.com/KDE/plasma-wayland-protocols"),
    ]:
        def notices(folder, crate=crate):
            found = [("notices of the protocol files", wayland_notices(folder))]
            if crate == "wayland-protocols-plasma":
                lgpl = folder / "plasma-wayland-protocols" / "LICENSES" / "LGPL-2.1-or-later.txt"
                found.append(("LGPL-2.1-or-later", read(lgpl)))
            return found

        within(crate, name, licence, source, notices)

    # The standard library, linked into the program like any crate.
    version = run("rustc", "--version").split()[1]
    library = sysroot / "lib" / "rustlib" / "src" / "rust" / "library"
    if not library.is_dir():
        stop("the standard library's sources are missing: rustup component add rust-src")
    page = (toolchain / "COPYRIGHT-library.html").read_text(encoding="utf-8")
    in_tree = page[page.index('<h2 id="in-tree-files">'):page.index('<h2 id="out-of-tree-dependencies">')]
    in_tree = html.unescape(re.sub(r"<[^>]+>", "", in_tree))
    in_tree = "\n".join(line.strip() for line in in_tree.split("\n"))
    in_tree = re.sub(r"\n{2,}", "\n\n", in_tree).strip()
    component("std", "LW", f"Rust {version}", "Apache-2.0 OR MIT", "rust-lang.org",
              [("its copyright notices, from the toolchain", in_tree), ("MIT", standard("MIT")),
               ("Apache-2.0", standard("Apache-2.0")), ("Unicode-3.0", standard("Unicode-3.0")),
               ("compiler-builtins", read(library / "compiler-builtins" / "LICENSE.txt"))])
    target_libs = Path(run("rustc", "--print", "target-libdir").strip())
    # A library's file name has `_` where its package may have `-`, or `_` as well.
    rlibs = {p.name.removeprefix("lib").rsplit("-", 1)[0] for p in target_libs.glob("*.rlib")}
    lock = read(library / "Cargo.lock")
    for name, used, source in re.findall(r'name = "([^"]+)"\nversion = "([^"]+)"\n(source = )?', lock):
        if not source or name.replace("-", "_") not in rlibs or name in STD_NOT_LINKED:
            continue
        folder = library / "vendor" / f"{name}-{used}"
        files = licence_files(folder, None) if folder.is_dir() else []
        if not files:
            stop(f"the standard library's {name} {used} has no licence file")
        numbers = [texts.add(f"{name} {used} of the standard library", p.name, read(p)) for p in files]
        licence = re.search(r'(?m)^license = "([^"]+)"', read(folder / "Cargo.toml"))
        licence = either(licence.group(1)) if licence else "see its file"
        rows.append(("std", "LW", f"{name} {used}", licence, "in the Rust standard library"))
        index.append((f"{name} {used} (standard library)", licence, numbers, ""))

    write(rows, index, texts, mpl, f"# from Cargo.lock {lock_hash()}, {run('rustc', '--version').strip()}")
    print(f"{len(crates)} crates, {sum(r[0] != 'crate' for r in rows)} other parts, {len(texts.users)} texts")


def lock_hash():
    """FNV-1a of Cargo.lock without its carriage returns, as tests/credits_tests.rs takes it."""
    value = 0xcbf29ce484222325
    for byte in (ROOT / "Cargo.lock").read_bytes().replace(b"\r", b""):
        value = ((value ^ byte) * 0x100000001b3) % (1 << 64)
    return f"{value:016x}"


def write(rows, index, texts, mpl, made_from):
    head = ["# Written by scripts/credits.py; do not edit. Tab-separated:",
            "# crate, platforms (L Linux, W Windows), name, version, licence",
            "# font | data | std, platforms, name, licence (empty: none found), copyright or source",
            made_from]
    lines = head + ["\t".join(" ".join(field.split()) for field in row) for row in rows]
    (ROOT / "assets" / "credits.tsv").write_text("\n".join(lines) + "\n", encoding="utf-8")

    rule = "=" * 78
    out = [
        "THIRD-PARTY SOFTWARE, FONTS AND DATA",
        "",
        "Other people's work that is in this game, and the terms it comes under. Written by",
        "scripts/credits.py from the game's Cargo.lock; do not edit. It covers the Linux and the",
        "Windows build together. Where a package offers a choice of licences, all the texts it",
        "ships are given.",
        "",
        "MPL-2.0. The following are used unchanged. Their source code, under the Mozilla Public",
        "License 2.0, can be had at these addresses:",
        "",
        *(f"  {name} {version}: https://crates.io/crates/{name}/{version}" for name, version in mpl),
        "",
        "Unicode. Data from the Unicode Character Database and CLDR is included, copyright Unicode,",
        "Inc., under the Unicode License (texts below).",
        "",
        "KDE Plasma protocols. The Linux build holds code made from KDE's Wayland protocol",
        "definitions, whose headers name the LGPL 2.1 or later. The definitions are at",
        "https://github.com/KDE/plasma-wayland-protocols and in the wayland-protocols-plasma crate.",
        "",
        "Every crate listed is published at https://crates.io/crates/NAME/VERSION, but for",
        "bevy_atmos, which is in the game's own source tree.",
        "",
        rule,
        "WHAT IS INCLUDED",
        rule,
        "",
    ]
    for name, licence, numbers, detail in index:
        which = ", ".join(f"[{n}]" for n in sorted(set(numbers)))
        out.append(f"{name}: {licence}. Texts {which}")
        if detail:
            out.append(f"    {detail}")
    out += ["", rule, "TEXTS", rule]
    for number, text, users in texts.users.values():
        out += ["", rule, f"[{number}] for: " + "; ".join(users), rule, "", text]
    (ROOT / "assets" / "THIRD_PARTY_LICENSES.txt").write_text("\n".join(out) + "\n", encoding="utf-8")

    (ROOT / "assets" / "fonts" / "OFL.txt").write_bytes((TEXTS / "noto-OFL.txt").read_bytes())


if __name__ == "__main__":
    main()
