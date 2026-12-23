//! Contract between the Blender export and the game code.
//!
//! Reads every GLB the game loads (JSON chunk and accessor bounds only, no GPU and no window) and
//! checks the rules of PLAN.md section 4 that the loader in `src/bukhanka/assets.rs` relies on.
//! Positions are in Bevy axes: Bevy (x, y, z) = Blender (x, z, -y).

use bevy::math::{Mat4, Quat, Vec3};
use my_golf_4_car::bukhanka::body_layout::{WIPER_SWEEP, wiper_axis, wiper_sign};
use my_golf_4_car::bukhanka::shelf_items::{CODE_BUILT, SHELF_ITEMS, rest_pose};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// `(node name, file, file)`: names that two GLBs may share, each with its reason. Keep it empty
/// unless a duplicate is intended; the loader's registry keeps only the last one it sees.
const ALLOWED_DUPLICATES: &[(&str, &str, &str)] = &[];

const BODY: &str = "04_body_bukhanka.glb";
const BODY_TRIANGLE_BUDGET: u64 = 60_000;

struct Glb {
    file: String,
    json: Value,
    nodes: Vec<Node>,
}

struct Node {
    name: String,
    parent: Option<usize>,
    mesh: Option<usize>,
    local: Mat4,
    world: Mat4,
}

#[derive(Clone, Copy, Debug)]
struct Bounds {
    lo: Vec3,
    hi: Vec3,
}

impl Bounds {
    const EMPTY: Self = Self { lo: Vec3::MAX, hi: Vec3::MIN };

    fn distance(&self, p: Vec3) -> f32 {
        p.distance(p.clamp(self.lo, self.hi))
    }
}

fn repo() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}

/// JSON chunk of a binary glTF 2.0 file.
fn glb_json(bytes: &[u8]) -> Result<Value, String> {
    let word = |at: usize| {
        bytes
            .get(at..at + 4)
            .map(|b| u32::from_le_bytes(b.try_into().unwrap()))
            .ok_or_else(|| format!("file ends before byte {}", at + 4))
    };
    if bytes.get(..4) != Some(b"glTF") || word(4)? != 2 {
        return Err("not a binary glTF 2 file".into());
    }
    if word(8)? as usize != bytes.len() {
        return Err(format!("header says {} bytes, file has {}", word(8)?, bytes.len()));
    }
    if word(16)? != 0x4E4F_534A {
        return Err("the first chunk is not JSON".into());
    }
    let json = bytes
        .get(20..20 + word(12)? as usize)
        .ok_or("the JSON chunk is cut off")?;
    serde_json::from_slice(json).map_err(|e| e.to_string())
}

fn list<'a>(v: &'a Value, key: &str) -> &'a [Value] {
    v[key].as_array().map_or(&[], Vec::as_slice)
}

fn floats<const N: usize>(v: &Value, default: [f32; N]) -> [f32; N] {
    match v.as_array() {
        Some(a) => {
            assert_eq!(a.len(), N, "expected {N} numbers in {v}");
            std::array::from_fn(|i| a[i].as_f64().unwrap() as f32)
        }
        None => default,
    }
}

fn local_matrix(node: &Value) -> Mat4 {
    if node["matrix"].is_array() {
        return Mat4::from_cols_array(&floats(&node["matrix"], [0.0; 16]));
    }
    Mat4::from_scale_rotation_translation(
        Vec3::from(floats(&node["scale"], [1.0; 3])),
        Quat::from_array(floats(&node["rotation"], [0.0, 0.0, 0.0, 1.0])),
        Vec3::from(floats(&node["translation"], [0.0; 3])),
    )
}

impl Glb {
    fn read(path: &Path) -> Self {
        let file = path.file_name().unwrap().to_string_lossy().into_owned();
        let bytes = std::fs::read(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let json = glb_json(&bytes).unwrap_or_else(|e| panic!("{file}: {e}"));
        let mut nodes: Vec<Node> = list(&json, "nodes")
            .iter()
            .map(|n| Node {
                name: n["name"].as_str().unwrap_or_default().to_owned(),
                parent: None,
                mesh: n["mesh"].as_u64().map(|m| m as usize),
                local: local_matrix(n),
                world: Mat4::IDENTITY,
            })
            .collect();
        for (i, n) in list(&json, "nodes").iter().enumerate() {
            for child in list(n, "children") {
                nodes[child.as_u64().unwrap() as usize].parent = Some(i);
            }
        }
        for i in 0..nodes.len() {
            let (mut world, mut up) = (nodes[i].local, nodes[i].parent);
            while let Some(p) = up {
                world = nodes[p].local * world;
                up = nodes[p].parent;
            }
            nodes[i].world = world;
        }
        Self { file, json, nodes }
    }

    fn node(&self, name: &str) -> Option<&Node> {
        self.nodes.iter().find(|n| n.name == name)
    }

    fn primitives(&self, mesh: usize) -> &[Value] {
        list(&self.json["meshes"][mesh], "primitives")
    }

    /// Bounds of a node's own mesh after `m`, from the corners of the POSITION accessor bounds.
    fn mesh_bounds(&self, node: &Node, m: Mat4) -> Option<Bounds> {
        let mut out = Bounds::EMPTY;
        for prim in self.primitives(node.mesh?) {
            let acc = &self.json["accessors"][prim["attributes"]["POSITION"].as_u64()? as usize];
            let lo = Vec3::from(floats(&acc["min"], [f32::NAN; 3]));
            let hi = Vec3::from(floats(&acc["max"], [f32::NAN; 3]));
            assert!(lo.is_finite() && hi.is_finite(), "{}: {} has no POSITION bounds", self.file, node.name);
            for c in 0..8 {
                let pick = |bit: usize, a: f32, b: f32| if c >> bit & 1 == 0 { a } else { b };
                let p = m.transform_point3(Vec3::new(pick(0, lo.x, hi.x), pick(1, lo.y, hi.y), pick(2, lo.z, hi.z)));
                out.lo = out.lo.min(p);
                out.hi = out.hi.max(p);
            }
        }
        (out.lo.x <= out.hi.x).then_some(out)
    }

    fn triangles(&self, mesh: usize) -> u64 {
        self.primitives(mesh)
            .iter()
            .map(|p| {
                assert_eq!(p["mode"].as_u64().unwrap_or(4), 4, "{}: only triangle lists are expected", self.file);
                let acc = p["indices"].as_u64().or(p["attributes"]["POSITION"].as_u64()).unwrap();
                self.json["accessors"][acc as usize]["count"].as_u64().unwrap() / 3
            })
            .sum()
    }
}

fn game_sources() -> Vec<(PathBuf, String)> {
    let mut out: Vec<_> = std::fs::read_dir(repo().join("src/bukhanka"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|x| x == "rs"))
        .map(|p| {
            let text = std::fs::read_to_string(&p).unwrap();
            (p, text)
        })
        .collect();
    out.sort();
    out
}

/// `(line, text)` of every string literal in Rust source, with comments left out.
fn string_literals(src: &str) -> Vec<(usize, String)> {
    let c: Vec<char> = src.chars().collect();
    let at = |i: usize| c.get(i).copied().unwrap_or('\0');
    let (mut i, mut line, mut out) = (0, 1, Vec::new());
    while i < c.len() {
        match c[i] {
            '/' if at(i + 1) == '/' => {
                while i < c.len() && c[i] != '\n' {
                    i += 1;
                }
                continue;
            }
            '/' if at(i + 1) == '*' => {
                let mut depth = 0;
                while i < c.len() {
                    if c[i] == '/' && at(i + 1) == '*' {
                        depth += 1;
                        i += 1;
                    } else if c[i] == '*' && at(i + 1) == '/' {
                        depth -= 1;
                        i += 1;
                    } else if c[i] == '\n' {
                        line += 1;
                    }
                    i += 1;
                    if depth == 0 {
                        break;
                    }
                }
                continue;
            }
            // A char literal such as '"' or '\'', not a lifetime.
            '\'' if at(i + 1) == '\\' || at(i + 2) == '\'' => {
                i += if at(i + 1) == '\\' { 3 } else { 2 };
                while i < c.len() && c[i] != '\'' {
                    i += 1;
                }
            }
            '"' => {
                let mut hashes = 0;
                while hashes < i && c[i - 1 - hashes] == '#' {
                    hashes += 1;
                }
                let raw = i > hashes && c[i - 1 - hashes] == 'r';
                let (start, mut text) = (line, String::new());
                i += 1;
                while i < c.len() {
                    if c[i] == '"' && (!raw || (1..=hashes).all(|k| at(i + k) == '#')) {
                        break;
                    }
                    if c[i] == '\\' && !raw {
                        i += 1;
                    }
                    if at(i) == '\n' {
                        line += 1;
                    }
                    text.push(at(i));
                    i += 1;
                }
                out.push((start, text));
            }
            '\n' => line += 1,
            _ => {}
        }
        i += 1;
    }
    out
}

/// Every GLB named in the game code, sorted by file name.
fn glbs() -> &'static [Glb] {
    static ALL: OnceLock<Vec<Glb>> = OnceLock::new();
    ALL.get_or_init(|| {
        let files: BTreeSet<String> = game_sources()
            .iter()
            .flat_map(|(_, text)| string_literals(text))
            .filter_map(|(_, s)| Some(s.strip_prefix("models/")?.split_once(".glb")?.0.to_owned() + ".glb"))
            .collect();
        files.iter().map(|f| Glb::read(&repo().join("assets/models").join(f))).collect()
    })
}

fn body() -> &'static Glb {
    glbs().iter().find(|g| g.file == BODY).unwrap()
}

/// Fails with every violation at once, one per line.
fn check(rule: &str, bad: Vec<String>) {
    assert!(bad.is_empty(), "{rule}: {} violation(s)\n  {}", bad.len(), bad.join("\n  "));
}

#[test]
fn every_loaded_glb_parses() {
    let files: Vec<_> = glbs().iter().map(|g| g.file.as_str()).collect();
    println!("{} GLBs: {files:?}", files.len());
    for (_, path) in my_golf_4_car::bukhanka::assets::BUKHANKA_GLBS {
        let file = path.trim_start_matches("models/").trim_end_matches("#Scene0");
        assert!(files.contains(&file), "{file} was not picked up from the sources");
    }
    for g in glbs() {
        let meshes = g.nodes.iter().filter(|n| n.mesh.is_some()).count();
        println!("{:36} {:4} nodes, {meshes:4} with a mesh", g.file, g.nodes.len());
        assert!(meshes > 0, "{}: no meshes", g.file);
        assert!(g.nodes.iter().all(|n| !n.name.is_empty()), "{}: a node has no name", g.file);
        for n in g.nodes.iter().filter(|n| n.mesh.is_some()) {
            assert!(g.mesh_bounds(n, n.world).is_some(), "{}: {} has an empty mesh", g.file, n.name);
        }
    }
    assert!(glb_json(b"glTF\x02\0\0\0").is_err() && glb_json(b"").is_err());
}

#[test]
fn string_scanner_reads_rust_literals() {
    let src = "// \"Part_No\"\nlet a = \"Part_\\\"A\"; /* \"x\" /* \"y\" */ */ let q = '\"';\nf(r#\"raw \"b\" \"#, 'a', &'static_x \"last\");";
    let got: Vec<_> = string_literals(src);
    let want = [(2, "Part_\"A"), (3, "raw \"b\" "), (3, "last")];
    assert_eq!(got.iter().map(|(l, s)| (*l, s.as_str())).collect::<Vec<_>>(), want);
}

#[test]
fn colliders_have_identity_transforms() {
    let mut bad = Vec::new();
    for g in glbs() {
        for n in g.nodes.iter().filter(|n| n.name.starts_with("Col_")) {
            if !n.local.abs_diff_eq(Mat4::IDENTITY, 1e-4) {
                let (s, r, t) = n.local.to_scale_rotation_translation();
                bad.push(format!("{}: {} offset {t} rotation {r} scale {s}", g.file, n.name));
            }
        }
    }
    check("Col_* nodes need an identity transform", bad);
}

#[test]
fn no_cameras_or_lights() {
    let mut bad = Vec::new();
    for g in glbs() {
        if !list(&g.json, "cameras").is_empty() {
            bad.push(format!("{}: cameras", g.file));
        }
        for key in ["extensionsUsed", "extensionsRequired"] {
            if list(&g.json, key).iter().any(|e| e == "KHR_lights_punctual") {
                bad.push(format!("{}: {key} lists KHR_lights_punctual", g.file));
            }
        }
        for n in list(&g.json, "nodes") {
            if n["camera"].is_u64() || n["extensions"]["KHR_lights_punctual"].is_object() {
                bad.push(format!("{}: {}", g.file, n["name"]));
            }
        }
    }
    check("cameras and lights stay in Blender", bad);
}

#[test]
fn node_names_are_unique() {
    let mut files: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for g in glbs() {
        for n in &g.nodes {
            files.entry(&n.name).or_default().push(&g.file);
        }
    }
    let allowed = |name: &str, f: &[&str]| {
        ALLOWED_DUPLICATES
            .iter()
            .any(|&(n, a, b)| n == name && (f == [a, b] || f == [b, a]))
    };
    let bad = files
        .iter()
        .filter(|(name, f)| f.len() > 1 && !allowed(name, f))
        .map(|(name, f)| format!("{name}: {}", f.join(", ")))
        .collect();
    check("node names are unique across the GLBs", bad);
    for (name, ..) in ALLOWED_DUPLICATES {
        assert!(files.get(name).is_some_and(|f| f.len() > 1), "{name} is no longer a duplicate, drop it");
    }
}

/// The loader tells a primitive from a real child node by this prefix. Fasteners are the exception:
/// all bolts of a size share one mesh, named after its prototype in `fasteners.glb`.
#[test]
fn mesh_names_start_with_the_node_name() {
    let library = glbs().iter().find(|g| g.file == "fasteners.glb").unwrap();
    let is_fastener = |n: &str| ["Bolt_", "Lug_Nut_", "U_Bolt_", "Hose_Clamp"].iter().any(|p| n.starts_with(p));
    let (mut bad, mut shared) = (Vec::new(), 0);
    for g in glbs() {
        for n in &g.nodes {
            let Some(m) = n.mesh else { continue };
            let mesh = g.json["meshes"][m]["name"].as_str().unwrap_or_default();
            if mesh.starts_with(&n.name) {
                continue;
            }
            if is_fastener(&n.name) && library.node(mesh).is_some() {
                shared += 1;
            } else {
                bad.push(format!("{}: node {} has mesh {mesh:?}", g.file, n.name));
            }
        }
    }
    println!("{shared} fasteners share a prototype mesh");
    check("mesh names start with the node name", bad);
}

#[test]
fn anchors_sit_on_their_doors_and_lamps() {
    const ANCHOR_REACH_M: f32 = 0.25;
    // (anchor, part it belongs to, sign of X). `_FL`, `CargoR`, `RearL` are on -X, `Headlight_L` on +X.
    let wanted = [
        ("Anchor_DoorHandle_FL", "Part_Body_Door_FL", -1.0),
        ("Anchor_DoorHandle_FR", "Part_Body_Door_FR", 1.0),
        ("Anchor_DoorHandle_CargoR", "Part_Body_CargoDoor_R", -1.0),
        ("Anchor_DoorHandle_RearL", "Part_Body_RearDoor_L", -1.0),
        ("Anchor_DoorHandle_RearR", "Part_Body_RearDoor_R", 1.0),
        ("Anchor_Headlight_L", "Part_Body_Headlight_L", 1.0),
        ("Anchor_Headlight_R", "Part_Body_Headlight_R", -1.0),
    ];
    let g = body();
    let mut bad = Vec::new();
    for (anchor, part, side) in wanted {
        let part_node = g.node(part).unwrap_or_else(|| panic!("{part} is missing"));
        let bounds = g.mesh_bounds(part_node, part_node.world).unwrap();
        let Some(a) = g.node(anchor) else {
            bad.push(format!("{anchor} is missing"));
            continue;
        };
        let at = a.world.w_axis.truncate();
        println!("{anchor:26} at {at}, {:.3} m from {part}", bounds.distance(at));
        if bounds.distance(at) > ANCHOR_REACH_M {
            bad.push(format!("{anchor} at {at} is {:.3} m from {part} {bounds:?}", bounds.distance(at)));
        }
        if at.x * side <= 0.0 {
            bad.push(format!("{anchor} is on the wrong side: x = {:.3}", at.x));
        }
        // A handle must swing with its door.
        if part.contains("Door") && a.parent.map(|p| g.nodes[p].name.as_str()) != Some(part) {
            bad.push(format!("{anchor} is not parented to {part}"));
        }
    }
    check("anchors", bad);
}

#[test]
fn names_in_the_code_exist_in_the_glbs() {
    let nodes: BTreeSet<&str> = glbs().iter().flat_map(|g| &g.nodes).map(|n| n.name.as_str()).collect();
    let known = |s: &str| nodes.range(s..).next().is_some_and(|n| n.starts_with(s));
    let (mut bad, mut seen) = (Vec::new(), 0);
    for (path, text) in game_sources() {
        for (line, literal) in string_literals(&text) {
            for word in literal.split(|c: char| !c.is_ascii_alphanumeric() && c != '_') {
                if ["Part_", "Tool_", "Conn_"].iter().any(|p| word.starts_with(p)) {
                    seen += 1;
                    if !known(word) {
                        bad.push(format!("{}:{line}: {word}", path.file_name().unwrap().to_string_lossy()));
                    }
                }
            }
        }
    }
    println!("{seen} Part_/Tool_/Conn_ names in src/bukhanka");
    assert!(seen > 200, "the scanner found only {seen} names");
    check("Part_/Tool_/Conn_ strings name a node or a prefix of one", bad);
}

#[test]
fn body_stays_in_its_triangle_budget() {
    let g = body();
    let mut per_part: Vec<(u64, &str)> = g
        .nodes
        .iter()
        .filter(|n| !n.name.starts_with("Col_"))
        .filter_map(|n| Some((g.triangles(n.mesh?), n.name.as_str())))
        .collect();
    per_part.sort_unstable_by(|a, b| b.cmp(a));
    let total: u64 = per_part.iter().map(|p| p.0).sum();
    println!("module 04: {total} triangles, largest {:?}", &per_part[..8.min(per_part.len())]);
    assert!(total <= BODY_TRIANGLE_BUDGET, "module 04 has {total} triangles, budget {BODY_TRIANGLE_BUDGET}");
}

/// A door turns about its origin, so the origin must be on the hinge edge of its mesh.
#[test]
fn door_origins_are_on_the_hinge_edge() {
    const EDGE_M: f32 = 0.05;
    let g = body();
    let mut bad = Vec::new();
    // (door, local axis from the hinge across the leaf)
    for (door, across) in [
        ("Part_Body_Door_FL", Vec3::NEG_Z),
        ("Part_Body_Door_FR", Vec3::NEG_Z),
        ("Part_Body_CargoDoor_R", Vec3::NEG_Z),
        ("Part_Body_RearDoor_L", Vec3::X),
        ("Part_Body_RearDoor_R", Vec3::NEG_X),
    ] {
        let n = g.node(door).unwrap_or_else(|| panic!("{door} is missing"));
        let b = g.mesh_bounds(n, Mat4::IDENTITY).unwrap();
        let (p, q) = (b.lo.dot(across), b.hi.dot(across));
        let (near, far) = (p.min(q), p.max(q));
        // Thickness axis: the pin may stand proud of the skin, but not float away from it.
        let thick = if across.z != 0.0 { Vec3::X } else { Vec3::Z };
        let off = Bounds { lo: b.lo * thick, hi: b.hi * thick }.distance(Vec3::ZERO);
        println!("{door:24} leaf {near:.3}..{far:.3} m from the hinge, {off:.3} m off the skin");
        if near.abs() > EDGE_M || far < 0.4 || off > EDGE_M {
            bad.push(format!("{door}: leaf spans {near:.3}..{far:.3} from its origin, {off:.3} off its skin"));
        }
    }
    check("door origins", bad);
}

/// Names that Phase 0A adds and removes.
#[test]
fn phase_0a_parts_are_exported() {
    let names: BTreeSet<&str> = glbs().iter().flat_map(|g| &g.nodes).map(|n| n.name.as_str()).collect();
    let mut bad = Vec::new();
    let new = "Part_Body_Windshield Part_Body_SideGlass_L1 Part_Body_SideGlass_L2 Part_Body_SideGlass_L3 \
        Part_Body_SideGlass_L4 Part_Body_SideGlass_R1 Part_Body_SideGlass_R2 Part_Body_SideGlass_R3 \
        Part_Body_Plate_Front Part_Body_Plate_Rear Socket_Bolt_M6_PlateFront_01 Socket_Bolt_M6_PlateFront_02 \
        Socket_Bolt_M6_PlateRear_01 Socket_Bolt_M6_PlateRear_02";
    bad.extend(new.split_whitespace().filter(|n| !names.contains(n)).map(|n| format!("{n} is missing")));
    for old in ["Part_Body_Windshield_L", "Part_Body_Windshield_R", "Part_Frame_Bumper_Front", "Part_Frame_Bumper_Rear"] {
        if names.contains(old) {
            bad.push(format!("{old} should be gone"));
        }
    }
    check("Phase 0A part list", bad);
}

fn parent_name<'a>(g: &'a Glb, n: &Node) -> Option<&'a str> {
    n.parent.map(|p| g.nodes[p].name.as_str())
}

/// The game drives the pane on the +X side with `WindowCrank_L` and the one on -X with `_R`.
#[test]
fn window_cranks_hang_on_the_doors_of_their_side() {
    let g = body();
    let mut bad = Vec::new();
    for (crank, door, side) in [
        ("Part_Door_WindowCrank_L", "Part_Body_Door_FR", 1.0),
        ("Part_Door_WindowCrank_R", "Part_Body_Door_FL", -1.0),
    ] {
        let n = g.node(crank).unwrap_or_else(|| panic!("{crank} is missing"));
        if parent_name(g, n) != Some(door) || n.world.w_axis.x * side <= 0.0 {
            bad.push(format!("{crank}: under {:?} at x = {:.3}", parent_name(g, n), n.world.w_axis.x));
        }
    }
    check("window cranks", bad);
}

/// The game turns a needle about its local Z from the pose it was exported in.
#[test]
fn needles_are_built_to_turn_about_their_z() {
    let g = body();
    let mut bad = Vec::new();
    for needle in ["Speed", "Temp", "Oil", "Amp", "Fuel"] {
        let name = format!("Part_Needle_{needle}");
        let n = g.node(&name).unwrap_or_else(|| panic!("{name} is missing"));
        let (_, rest, at) = n.local.to_scale_rotation_translation();
        let mesh = g.mesh_bounds(n, Mat4::IDENTITY).unwrap();
        // The dial faces the driver, who sits on +X.
        if !(rest * Vec3::Z).abs_diff_eq(Vec3::Z, 1e-3) || at.x <= 0.0 {
            bad.push(format!("{name}: rest {rest} at {at}"));
        }
        if mesh.hi.y < 0.01 || mesh.hi.y < -mesh.lo.y {
            bad.push(format!("{name}: does not point up from its origin, {mesh:?}"));
        }
    }
    check("gauge needles", bad);
}

#[test]
fn glovebox_lid_hinges_on_its_bottom_edge() {
    let g = body();
    let lid = g.node("Part_Body_GloveboxLid").expect("Part_Body_GloveboxLid is missing");
    let b = g.mesh_bounds(lid, Mat4::IDENTITY).unwrap();
    assert!(b.lo.y > -0.02 && b.hi.y > 0.10, "the lid does not stand up from its hinge: {b:?}");
}

/// Rules for the door panes, the folding table and the rear lamp. A body without them passes.
#[test]
fn optional_interior_parts_are_built_as_the_game_reads_them() {
    let g = body();
    let mut bad = Vec::new();
    for side in ["FL", "FR"] {
        let name = format!("Part_Door_Glass_{side}");
        let Some(glass) = g.node(&name) else { continue };
        if parent_name(g, glass) != Some(&format!("Part_Body_Door_{side}")) {
            bad.push(format!("{name} is under {:?}", parent_name(g, glass)));
        }
        let anchor = format!("Anchor_GlassDown_{side}");
        match g.node(&anchor) {
            Some(a) if parent_name(g, a) == Some(&name) => {
                let travel = a.world.w_axis.truncate() - glass.world.w_axis.truncate();
                if !(0.30..=0.40).contains(&travel.length()) || travel.y > -0.30 {
                    bad.push(format!("{anchor}: travel {travel} is not about 0.36 m down"));
                }
            }
            _ => bad.push(format!("{anchor} is not a child of {name}")),
        }
    }
    if let Some(table) = g.node("Part_Body_FoldingTable") {
        let b = g.mesh_bounds(table, table.world).unwrap();
        let hinge = table.world.w_axis.truncate();
        // Deployed: flat, and reaching back from a hinge behind the partition (Bevy z <= 0.64).
        if b.hi.y - b.lo.y >= b.hi.z - b.lo.z || (b.hi.z - hinge.z).abs() > 0.05 || hinge.z > 0.645 {
            bad.push(format!("Part_Body_FoldingTable: hinge {hinge}, mesh {b:?}"));
        }
        if g.node("Leg_FoldingTable").and_then(|l| parent_name(g, l)) != Some("Part_Body_FoldingTable") {
            bad.push("Leg_FoldingTable is not a child of the table".to_owned());
        }
        // Folded as the game does it: the table by -1.57 about X, the leg by -1.57 more on the table.
        let turn = |about: Vec3| {
            Mat4::from_translation(about) * Mat4::from_rotation_x(-1.57) * Mat4::from_translation(-about)
        };
        let leg = g.node("Leg_FoldingTable").map(|l| (l, turn(hinge) * turn(l.world.w_axis.truncate()) * l.world));
        for (node, m) in std::iter::once((table, turn(hinge) * table.world)).chain(leg) {
            let Some(f) = g.mesh_bounds(node, m) else { continue };
            // The partition's rear face is at Bevy z 0.640.
            if f.hi.z > 0.6405 {
                bad.push(format!("folded, {} goes into the partition: z up to {}", node.name, f.hi.z));
            }
            if node.name == "Part_Body_FoldingTable" && f.hi.y > hinge.y + 0.02 {
                bad.push(format!("folded, the table does not hang below its hinge: {f:?}"));
            }
        }
        for side in ["L", "R"] {
            let socket = format!("Socket_Bolt_M6_FoldTable_{side}");
            if g.node(&socket).and_then(|s| parent_name(g, s)) != Some("Part_Body_FoldingTable") {
                bad.push(format!("{socket} is not a child of the table"));
            }
        }
    }
    if let Some(lamp) = g.node("Part_Elec_CabinLamp_Rear") {
        let at = lamp.world.w_axis.truncate();
        if at.y < 1.85 || at.z > -0.8 {
            bad.push(format!("Part_Elec_CabinLamp_Rear is not on the rear ceiling: {at}"));
        }
    }
    check("interior parts", bad);
}

/// Names that Phase 0B adds and removes.
#[test]
fn phase_0b_parts_are_exported() {
    let names: BTreeSet<&str> = glbs().iter().flat_map(|g| &g.nodes).map(|n| n.name.as_str()).collect();
    let mut bad = Vec::new();
    let new = "Part_Door_Glass_FL Part_Door_Glass_FR Anchor_GlassDown_FL Anchor_GlassDown_FR \
        Part_Body_FoldingTable Leg_FoldingTable Socket_Bolt_M6_FoldTable_L Socket_Bolt_M6_FoldTable_R \
        Part_Elec_CabinLamp_Rear Socket_Bolt_M6_CabinLampRear Socket_Bolt_M6_IgnSw Bolt_M6_IgnSw \
        Anchor_Glovebox Anchor_SteeringWheel_Grip_L Anchor_SteeringWheel_Grip_R";
    bad.extend(new.split_whitespace().filter(|n| !names.contains(n)).map(|n| format!("{n} is missing")));
    if names.contains("Part_Elec_IgnitionSwitch") {
        bad.push("Part_Elec_IgnitionSwitch should be gone".to_owned());
    }
    let g = body();
    let key = g.node("Part_Switch_IgnitionKey").expect("Part_Switch_IgnitionKey is missing");
    if let Some(socket) = g.node("Socket_Bolt_M6_IgnSw") {
        let below = key.world.w_axis.y - socket.world.w_axis.y;
        if parent_name(g, socket) != Some("Part_Switch_IgnitionKey") || !(0.015..=0.04).contains(&below) {
            bad.push(format!("Socket_Bolt_M6_IgnSw: under {:?}, {below:.3} m below the key", parent_name(g, socket)));
        }
    }
    for needle in ["Speed", "Temp", "Oil", "Amp", "Fuel"] {
        let name = format!("Part_Needle_{needle}");
        let rest = g.node(&name).map(|n| n.local.to_scale_rotation_translation().1);
        if !rest.is_some_and(|r| r.abs_diff_eq(Quat::IDENTITY, 1e-4)) {
            bad.push(format!("{name}: rest rotation is {rest:?}, not identity"));
        }
    }
    check("Phase 0B part list", bad);
}

fn module(prefix: &str) -> &'static Glb {
    glbs().iter().find(|g| g.file.starts_with(prefix)).unwrap_or_else(|| panic!("no {prefix} GLB"))
}

/// Parts, proxies, sockets, anchors, budgets and fasteners as Phase 0C exports them.
#[test]
fn phase_0c_parts_are_exported() {
    let mut bad = Vec::new();
    let vehicle = ["01_", "02_", "03_", "04_", "05_"].map(module);
    for g in vehicle {
        for (i, n) in g.nodes.iter().enumerate() {
            if !n.name.starts_with("Part_") || n.name == "Part_Body_MainShell" {
                continue;
            }
            let proxy = format!("Col_{}", &n.name["Part_".len()..]);
            if !g.nodes.iter().any(|c| c.parent == Some(i) && c.name == proxy) {
                bad.push(format!("{}: {} has no {proxy}", g.file, n.name));
            }
        }
    }
    let find = |name: &str| vehicle.iter().find_map(|g| Some((*g, g.node(name)?)));

    // (node, the parent it needs, if the code depends on one)
    let mut wanted: Vec<(String, Option<String>)> = Vec::new();
    let mut want = |node: &str, parent: Option<&str>| wanted.push((node.to_owned(), parent.map(str::to_owned)));
    want("Part_UMZ417_DrainPlug", None);
    want("Part_UMZ417_Dipstick", None);
    want("Part_Drive_Gear_4th", None);
    want("Part_Wheel_Tire_Spare", Some("Part_Wheel_Spare"));
    // The plug is loose when the bolts of its own part are.
    want("Socket_Bolt_M10_DrainPlug", Some("Part_UMZ417_DrainPlug"));
    want("Socket_Bolt_M8_TP_Band", Some("Part_Drive_Tailpipe"));
    want("Bolt_M8_TP_Band", Some("Socket_Bolt_M8_TP_Band"));
    for hose in ["Upper", "Lower"] {
        for end in ["01", "02"] {
            want(
                &format!("Socket_Bolt_M6_HoseClamp_{hose}_{end}"),
                Some(&format!("Part_UMZ417_RadiatorHose_{hose}")),
            );
        }
    }
    for anchor in ["DrainPlug", "Dipstick", "RadiatorCap", "OilFiller", "FuelFiller_L", "FuelFiller_R", "Exhaust_Tip"] {
        want(&format!("Anchor_{anchor}"), None);
    }
    want("Anchor_Yoke_FrontAxle", Some("Part_Axle_Front"));
    want("Anchor_Yoke_RearAxle", Some("Part_Axle_Rear"));
    want("Anchor_Yoke_TC_Front", Some("Part_Drive_TransferCase_RK"));
    want("Anchor_Yoke_TC_Rear", Some("Part_Drive_TransferCase_RK"));
    for (corner, axle) in [("FL", "Front"), ("FR", "Front"), ("RL", "Rear"), ("RR", "Rear")] {
        let axle = format!("Part_Axle_{axle}");
        want(&format!("Anchor_Shock_{corner}_Top"), None);
        want(&format!("Anchor_Shock_{corner}_Bot"), Some(&axle));
        want(&format!("Anchor_Spring_{corner}_Front"), None);
        want(&format!("Anchor_Spring_{corner}_Rear"), None);
        want(&format!("Anchor_Spring_{corner}_Axle"), Some(&axle));
        want(&format!("Anchor_Jack_{corner}"), None);
    }
    for (name, parent) in &wanted {
        match find(name) {
            None => bad.push(format!("{name} is missing")),
            Some((g, n)) if parent.is_some() && parent_name(g, n) != parent.as_deref() => {
                bad.push(format!("{name} is under {:?}, not {parent:?}", parent_name(g, n)));
            }
            _ => {}
        }
    }
    for old in ["Socket_Bolt_M8_TP_Clamp", "Bolt_M8_TP_Clamp"] {
        if find(old).is_some() {
            bad.push(format!("{old} should be gone"));
        }
    }
    let engine = module("02_");
    for (i, n) in engine.nodes.iter().enumerate() {
        if n.name.starts_with("Socket_Bolt_M6_HoseClamp_")
            && !engine.nodes.iter().any(|c| c.parent == Some(i) && c.name.starts_with("Hose_Clamp_"))
        {
            bad.push(format!("{} carries no Hose_Clamp_* mesh", n.name));
        }
    }

    // The game tilts each shaft about its origin, towards the pinion flange of its axle.
    let at = |name: &str| find(name).map(|(_, n)| n.world.w_axis.truncate());
    for (end, shaft) in [("Front", "Part_Drive_FrontDriveshaft"), ("Rear", "Part_Drive_RearDriveshaft")] {
        let (Some(tc), Some((g, n))) = (at(&format!("Anchor_Yoke_TC_{end}")), find(shaft)) else {
            continue;
        };
        let origin = n.world.w_axis.truncate();
        if tc.distance(origin) > 0.005 {
            bad.push(format!("Anchor_Yoke_TC_{end} at {tc} is off the origin of {shaft} at {origin}"));
        }
        let length = -g.mesh_bounds(n, Mat4::IDENTITY).unwrap().lo.z;
        if let Some(axle) = at(&format!("Anchor_Yoke_{end}Axle"))
            && (tc.distance(axle) - length).abs() > 0.03
        {
            bad.push(format!("{shaft} is {length:.3} m long, its flanges are {:.3} m apart", tc.distance(axle)));
        }
    }

    for g in &vehicle[..3] {
        for n in g.nodes.iter().filter(|n| n.name.starts_with("Conn_")) {
            bad.push(format!("{}: {} should be gone", g.file, n.name));
        }
    }
    let plugs = vehicle[4].nodes.iter().filter(|n| n.name.starts_with("Conn_")).count();
    if plugs != 22 {
        bad.push(format!("05 has {plugs} Conn_* terminals, not 22"));
    }

    for (g, budget) in [(vehicle[0], 75_000), (vehicle[1], 50_000), (vehicle[2], 42_000), (vehicle[4], 6_000)] {
        let total: u64 = g
            .nodes
            .iter()
            .filter(|n| !n.name.starts_with("Col_"))
            .filter_map(|n| Some(g.triangles(n.mesh?)))
            .sum();
        println!("{}: {total} triangles of {budget}", g.file);
        if total > budget {
            bad.push(format!("{}: {total} triangles, budget {budget}", g.file));
        }
    }

    let library = module("fasteners");
    for prototype in [
        "Bolt_M6_10mm",
        "Bolt_M8_13mm",
        "Bolt_M10_17mm",
        "Bolt_M12_19mm",
        "Lug_Nut_M14",
        "U_Bolt_Axle",
        "Hose_Clamp",
    ] {
        if library.node(prototype).is_none_or(|n| n.mesh.is_none()) {
            bad.push(format!("fasteners.glb has no {prototype} mesh"));
        }
    }
    check("Phase 0C", bad);
}

const WORKSHOP_TRIANGLE_BUDGET: u64 = 18_000;
const HEADED_TOOLS: [&str; 13] = [
    "Tool_Wrench_10mm",
    "Tool_Wrench_13mm",
    "Tool_Wrench_17mm",
    "Tool_Wrench_19mm",
    "Tool_Ratchet_Handle",
    "Tool_Socket_10mm",
    "Tool_Socket_13mm",
    "Tool_Socket_17mm",
    "Tool_Socket_19mm",
    "Tool_Screwdriver_Flat",
    "Tool_SparkPlugWrench",
    "Tool_LugWrench_Cross",
    "Tool_OilFilterWrench",
];

fn is_item(name: &str) -> bool {
    name.starts_with("Tool_") || name.starts_with("Item_")
}

/// Anchors, hinged lids, jack stages, fluid surfaces and the new items as Phase 0D exports them.
#[test]
fn phase_0d_parts_are_exported() {
    let mut bad = Vec::new();
    let files = ["06_", "jack_bottle_5t", "jack_floor_trolley"].map(module);
    let find = |name: &str| files.iter().find_map(|g| Some((*g, g.node(name)?)));

    // (node, the parent it needs)
    let mut wanted: Vec<(String, String)> = Vec::new();
    let mut want = |node: String, parent: &str| wanted.push((node, parent.to_owned()));
    for g in files {
        for n in &g.nodes {
            if is_item(&n.name) && !parent_name(g, n).is_some_and(is_item) {
                want(format!("Anchor_Grip_{}", n.name), &n.name);
            }
        }
    }
    for tool in HEADED_TOOLS {
        want(format!("Anchor_Head_{tool}"), tool);
    }
    for (count, kind, container) in [(8, "Toolbox", "Tool_Toolbox_Metal"), (10, "Backpack", "Item_Backpack_Canvas")] {
        for slot in 1..=count {
            want(format!("Anchor_Slot_{kind}_{slot:02}"), container);
        }
    }
    let jugs = ["Item_Canister_MotorOil_5L", "Item_Canister_Coolant_5L", "Tool_OilDrainPan"];
    for container in jugs {
        want(format!("Anchor_Spout_{container}"), container);
        want(format!("Part_FluidLevel_{container}"), container);
    }
    want("Anchor_Spout_Item_Jerrycan_20L".into(), "Item_Jerrycan_20L");
    for (suffix, body) in [("", "Tool_BottleJack"), ("_5T", "Tool_BottleJack_5T")] {
        want(format!("Part_Jack_Piston{suffix}"), body);
        want(format!("Part_Jack_Sleeve{suffix}"), body);
        want(format!("Anchor_Jack_Pad{suffix}"), &format!("Part_Jack_Piston{suffix}"));
    }
    for (lid, body) in [("Part_Toolbox_Lid", "Tool_Toolbox_Metal"), ("Part_Backpack_Flap", "Item_Backpack_Canvas")] {
        want(lid.into(), body);
    }
    for col in [
        "Tool_Socket_10mm",
        "Tool_Socket_13mm",
        "Tool_Socket_17mm",
        "Tool_Socket_19mm",
        "Tool_SparkPlugWrench",
        "Tool_BottleJack_5T",
        "Tool_FloorJack_Trolley",
    ] {
        want(format!("Col_{col}"), col);
    }
    want("Col_Toolbox_Lid".into(), "Part_Toolbox_Lid");
    want("Col_Backpack_Flap".into(), "Part_Backpack_Flap");
    for item in SHELF_ITEMS.iter().filter(|i| i.node != CODE_BUILT) {
        want(format!("Col_{}", item.node), item.node);
    }
    for (name, parent) in &wanted {
        match find(name) {
            None => bad.push(format!("{name} is missing")),
            Some((g, n)) if parent_name(g, n) != Some(parent.as_str()) => {
                bad.push(format!("{name} is under {:?}, not {parent}", parent_name(g, n)));
            }
            _ => {}
        }
    }

    // The game sets the pose of a loose item itself, and boxes these on their origin.
    let workshop = module("06_");
    for item in SHELF_ITEMS.iter().filter(|i| i.node != CODE_BUILT) {
        let Some(n) = workshop.node(item.node) else {
            bad.push(format!("{} is missing from 06", item.node));
            continue;
        };
        let (scale, rotation, _) = n.local.to_scale_rotation_translation();
        if !rotation.abs_diff_eq(Quat::IDENTITY, 1e-4) || !scale.abs_diff_eq(Vec3::ONE, 1e-4) {
            bad.push(format!("{}: rotation {rotation} and scale {scale} are lost in the game", item.node));
        }
        let Some(b) = workshop.mesh_bounds(n, Mat4::IDENTITY) else {
            bad.push(format!("{} has no mesh", item.node));
            continue;
        };
        if ((b.lo + b.hi) * 0.5).length() > 0.005 {
            bad.push(format!("{}: origin is {} off the centre of its bounds", item.node, (b.lo + b.hi) * 0.5));
        }
        // Laid down as the game lays it, it must fit the place kept for it.
        let size = b.hi - b.lo;
        let lying = (rest_pose(item, Some(size)).1.rotation * size).abs();
        let flat = |v: Vec3| (v.x.min(v.z), v.x.max(v.z));
        let (have, room) = (flat(lying), flat(item.expected));
        if lying.y > item.expected.y + 0.02 || have.0 > room.0 + 0.02 || have.1 > room.1 + 0.02 {
            bad.push(format!("{}: {lying} as it lies, SHELF_ITEMS has room for {}", item.node, item.expected));
        }
    }

    // Each surface is made at the full level, over an origin on the inner floor.
    for container in jugs {
        let Some((g, n)) = find(&format!("Part_FluidLevel_{container}")) else {
            continue;
        };
        let (scale, rotation, _) = n.local.to_scale_rotation_translation();
        match g.mesh_bounds(n, Mat4::IDENTITY) {
            Some(b)
                if b.lo.y > 0.01
                    && b.hi.y - b.lo.y < 0.002
                    && rotation.abs_diff_eq(Quat::IDENTITY, 1e-4)
                    && scale.abs_diff_eq(Vec3::ONE, 1e-4) => {}
            b => bad.push(format!("{}: not a flat surface above its origin: {b:?}", n.name)),
        }
    }

    // The game raises the piston by the lift and the sleeve by half of it.
    for (suffix, body, lift) in [("", "Tool_BottleJack", 0.28), ("_5T", "Tool_BottleJack_5T", 0.38)] {
        let height = |name: &str| {
            let (g, n) = find(name)?;
            g.mesh_bounds(n, n.world)
        };
        let [Some(body_b), Some(sleeve), Some(piston)] = [
            height(body),
            height(&format!("Part_Jack_Sleeve{suffix}")),
            height(&format!("Part_Jack_Piston{suffix}")),
        ] else {
            continue;
        };
        for (what, gap) in [
            ("sleeve leaves the body", body_b.hi.y - (sleeve.lo.y + lift * 0.5)),
            ("piston leaves the sleeve", (sleeve.hi.y + lift * 0.5) - (piston.lo.y + lift)),
        ] {
            if gap < 0.019 {
                bad.push(format!("{body}: the {what}, overlap {gap:.3} m at full lift"));
            }
        }
        for (what, stage) in [("sleeve", sleeve), ("piston", piston)] {
            if stage.lo.y < body_b.lo.y - 0.001 {
                bad.push(format!("{body}: the {what} sticks out below the jack at rest"));
            }
        }
    }

    for g in glbs().iter().filter(|g| g.file.starts_with("lamp_") || g.file.starts_with("jack_")) {
        for n in g.nodes.iter().filter(|n| n.parent.is_none()) {
            let at = n.local.w_axis.truncate();
            if at.length() > 1e-4 {
                bad.push(format!("{}: root {} is at {at}, not at the origin", g.file, n.name));
            }
        }
    }

    let total: u64 = workshop.nodes.iter().filter_map(|n| Some(workshop.triangles(n.mesh?))).sum();
    println!("{}: {total} triangles of {WORKSHOP_TRIANGLE_BUDGET}, proxies included", workshop.file);
    if total > WORKSHOP_TRIANGLE_BUDGET {
        bad.push(format!("{}: {total} triangles, budget {WORKSHOP_TRIANGLE_BUDGET}", workshop.file));
    }
    check("Phase 0D", bad);
}

const NAMES_FILE: &str = "docs/glb_names.txt";

/// Node names are the save-game IDs from Phase 0D on: a rename or removal needs a save migration.
/// After an export that changes them on purpose, rewrite the list (`<file> <node>` per line) with
///
/// ```sh
/// UPDATE_GLB_NAMES=1 cargo test --test glb_contract_tests glb_names_are_frozen
/// ```
#[test]
fn glb_names_are_frozen() {
    let current: BTreeSet<String> = glbs()
        .iter()
        .flat_map(|g| g.nodes.iter().map(move |n| format!("{} {}", g.file, n.name)))
        .collect();
    let path = repo().join(NAMES_FILE);
    let update = "UPDATE_GLB_NAMES=1 cargo test --test glb_contract_tests glb_names_are_frozen";
    if std::env::var("UPDATE_GLB_NAMES").is_ok_and(|v| v == "1") {
        let text: String = current.iter().map(|l| format!("{l}\n")).collect();
        std::fs::write(&path, text).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        println!("wrote {} names to {NAMES_FILE}", current.len());
        return;
    }
    let text = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("{NAMES_FILE}: {e}\nWrite it with: {update}"));
    let frozen: BTreeSet<String> = text.lines().filter(|l| !l.is_empty()).map(str::to_owned).collect();
    let diff: Vec<String> = frozen
        .difference(&current)
        .map(|l| format!("- {l}"))
        .chain(current.difference(&frozen).map(|l| format!("+ {l}")))
        .collect();
    assert!(
        diff.is_empty(),
        "node names differ from {NAMES_FILE} (- gone from the GLBs, + new in them):\n  {}\n\
         Renaming or removing breaks saves. If the change is meant: {update}",
        diff.join("\n  ")
    );
}

/// World-space triangles of the primitives of `node` whose material is `material`.
fn skin(glb: &Glb, bytes: &[u8], node: &str, material: &str) -> Vec<[Vec3; 3]> {
    let node = glb.nodes.iter().find(|n| n.name == node).unwrap_or_else(|| panic!("no node {node}"));
    let mesh = &list(&glb.json, "meshes")[node.mesh.expect("the node has no mesh")];
    // The binary chunk follows the JSON one.
    let json_len = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
    let bin = &bytes[20 + json_len + 8..];
    let accessor = |index: u64, width: usize| -> (usize, usize, usize, u64) {
        let a = &list(&glb.json, "accessors")[index as usize];
        let view = &list(&glb.json, "bufferViews")[a["bufferView"].as_u64().unwrap() as usize];
        let kind = a["componentType"].as_u64().unwrap();
        let size = match kind {
            5121 => 1,
            5123 => 2,
            _ => 4,
        };
        let start = view["byteOffset"].as_u64().unwrap_or(0) + a["byteOffset"].as_u64().unwrap_or(0);
        let stride = view["byteStride"].as_u64().map_or(size * width, |s| s as usize);
        (start as usize, stride, a["count"].as_u64().unwrap() as usize, kind)
    };
    let mut triangles = Vec::new();
    for primitive in list(mesh, "primitives") {
        let index = primitive["material"].as_u64().unwrap() as usize;
        if list(&glb.json, "materials")[index]["name"].as_str() != Some(material) {
            continue;
        }
        let (at, stride, count, _) = accessor(primitive["attributes"]["POSITION"].as_u64().unwrap(), 3);
        let points: Vec<Vec3> = (0..count)
            .map(|i| {
                let float = |c: usize| {
                    f32::from_le_bytes(bin[at + i * stride + c * 4..][..4].try_into().unwrap())
                };
                node.world.transform_point3(Vec3::new(float(0), float(1), float(2)))
            })
            .collect();
        let (at, stride, count, kind) = accessor(primitive["indices"].as_u64().unwrap(), 1);
        let corner = |i: usize| -> Vec3 {
            let here = &bin[at + i * stride..];
            points[match kind {
                5121 => here[0] as usize,
                5123 => u16::from_le_bytes(here[..2].try_into().unwrap()) as usize,
                _ => u32::from_le_bytes(here[..4].try_into().unwrap()) as usize,
            }]
        };
        triangles.extend((0..count / 3).map(|t| [corner(t * 3), corner(t * 3 + 1), corner(t * 3 + 2)]));
    }
    assert!(!triangles.is_empty(), "{} has no {material}", node.name);
    triangles
}

/// The closest point of a triangle to `p` (Ericson, Real-Time Collision Detection 5.1.5).
fn closest_on(p: Vec3, [a, b, c]: [Vec3; 3]) -> Vec3 {
    let (ab, ac, ap) = (b - a, c - a, p - a);
    let (d1, d2) = (ab.dot(ap), ac.dot(ap));
    if d1 <= 0.0 && d2 <= 0.0 {
        return a;
    }
    let bp = p - b;
    let (d3, d4) = (ab.dot(bp), ac.dot(bp));
    if d3 >= 0.0 && d4 <= d3 {
        return b;
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        return a + ab * (d1 / (d1 - d3));
    }
    let cp = p - c;
    let (d5, d6) = (ab.dot(cp), ac.dot(cp));
    if d6 >= 0.0 && d5 <= d6 {
        return c;
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        return a + ac * (d2 / (d2 - d6));
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && d4 - d3 >= 0.0 && d5 - d6 >= 0.0 {
        return b + (c - b) * ((d4 - d3) / ((d4 - d3) + (d5 - d6)));
    }
    let denom = 1.0 / (va + vb + vc);
    a + ab * (vb * denom) + ac * (vc * denom)
}

#[test]
fn the_wipers_stay_on_the_glass() {
    let bytes = std::fs::read(repo().join("assets/models").join(BODY)).unwrap();
    let glb = glbs().iter().find(|g| g.file == BODY).unwrap();
    let glass = skin(glb, &bytes, "Part_Body_Windshield", "MAT_Body_Glass");
    // Which side of the glass is out: forward and a little up.
    let out = Vec3::new(0.0, 0.55, 0.83);
    for (node, plus_x) in [("Part_Body_Wiper_L", true), ("Part_Body_Wiper_R", false)] {
        let pivot = glb.nodes.iter().find(|n| n.name == node).unwrap().world.w_axis.truncate();
        let blade: Vec<Vec3> = skin(glb, &bytes, node, "MAT_Body_BlackTrim")
            .into_iter()
            .flatten()
            .filter(|v| (v.x - pivot.x).abs() > 0.075)
            .collect();
        for step in 0..=14 {
            let angle = WIPER_SWEEP * step as f32 / 14.0;
            let turn = Quat::from_axis_angle(wiper_axis(plus_x), wiper_sign(plus_x) * angle);
            let off: Vec<(f32, f32)> = blade
                .iter()
                .map(|&v| {
                    let p = pivot + turn * (v - pivot);
                    let near = glass
                        .iter()
                        .map(|&t| closest_on(p, t))
                        .min_by(|a, b| a.distance_squared(p).total_cmp(&b.distance_squared(p)))
                        .unwrap();
                    ((v.x - pivot.x).abs(), (p - near).length().copysign((p - near).dot(out)))
                })
                .collect();
            for &(_, gap) in &off {
                assert!(gap > 0.001, "{node} at {angle}: {gap} from the glass");
            }
            // Along the blade, something at every station touches near enough to wipe.
            for station in [0.08, 0.17, 0.257, 0.345, 0.434] {
                let nearest = off
                    .iter()
                    .filter(|(along, _)| (along - station).abs() < 0.012)
                    .map(|&(_, gap)| gap)
                    .fold(f32::MAX, f32::min);
                assert!(nearest < 0.013, "{node} at {angle}, {station} m out: {nearest} off the glass");
            }
        }
    }
}
