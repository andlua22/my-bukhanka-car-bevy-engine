//! The exported vehicle parts, placed as the loader places them.

use bevy::math::{Mat4, Quat, Vec3};
use my_golf_4_car::bukhanka::fluids::VehicleFluids;
use my_golf_4_car::bukhanka::part_spec::part_spec;
use my_golf_4_car::bukhanka::vehicle_mass::{BALLAST, FluidHomes, MassPoint, fluid_points};
use serde_json::Value;

const VEHICLE_GLBS: [&str; 5] = [
    "01_frame_suspension",
    "02_engine_umz417",
    "03_transmission_drivetrain",
    "04_body_bukhanka",
    "05_wiring_electrical",
];

pub struct Part {
    pub name: String,
    /// Centre of the part's own mesh in the van's frame, with everything fitted.
    pub centre: Vec3,
    /// The `Part_*` nodes it hangs from, which take it with them when they come off.
    carriers: Vec<String>,
}

fn vec3(v: &Value, default: f32) -> Vec3 {
    v.as_array().map_or(Vec3::splat(default), |a| {
        Vec3::new(a[0].as_f64().unwrap() as f32, a[1].as_f64().unwrap() as f32, a[2].as_f64().unwrap() as f32)
    })
}

fn local_matrix(node: &Value) -> Mat4 {
    assert!(node.get("matrix").is_none(), "exporter writes TRS");
    let rotation = node["rotation"].as_array().map_or(Quat::IDENTITY, |r| {
        Quat::from_xyzw(
            r[0].as_f64().unwrap() as f32,
            r[1].as_f64().unwrap() as f32,
            r[2].as_f64().unwrap() as f32,
            r[3].as_f64().unwrap() as f32,
        )
    });
    Mat4::from_scale_rotation_translation(vec3(&node["scale"], 1.0), rotation, vec3(&node["translation"], 0.0))
}

fn walk(gltf: &Value, index: usize, parent: Mat4, carriers: &[String], out: &mut Vec<Part>) {
    let node = &gltf["nodes"][index];
    let world = parent * local_matrix(node);
    let name = node["name"].as_str().unwrap_or_default();
    let mut carried = carriers.to_vec();
    if name.starts_with("Part_") {
        let (mut lo, mut hi) = (Vec3::MAX, Vec3::MIN);
        if let Some(mesh) = node["mesh"].as_u64() {
            for primitive in gltf["meshes"][mesh as usize]["primitives"].as_array().unwrap() {
                let accessor = &gltf["accessors"][primitive["attributes"]["POSITION"].as_u64().unwrap() as usize];
                lo = lo.min(vec3(&accessor["min"], 0.0));
                hi = hi.max(vec3(&accessor["max"], 0.0));
            }
        }
        let local = if lo.x <= hi.x { (lo + hi) * 0.5 } else { Vec3::ZERO };
        out.push(Part { name: name.to_owned(), centre: world.transform_point3(local), carriers: carriers.to_vec() });
        carried.push(name.to_owned());
    }
    for child in node["children"].as_array().into_iter().flatten() {
        walk(gltf, child.as_u64().unwrap() as usize, world, &carried, out);
    }
}

pub fn exported_parts() -> Vec<Part> {
    let mut parts = Vec::new();
    for stem in VEHICLE_GLBS {
        let bytes = std::fs::read(format!("{}/assets/models/{stem}.glb", env!("CARGO_MANIFEST_DIR"))).unwrap();
        let length = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
        let gltf: Value = serde_json::from_slice(&bytes[20..20 + length]).unwrap();
        for root in gltf["scenes"][0]["nodes"].as_array().unwrap() {
            walk(&gltf, root.as_u64().unwrap() as usize, Mat4::IDENTITY, &[], &mut parts);
        }
    }
    parts
}

/// The van with default fluids, less the named parts and whatever hangs from them.
pub fn points(without: &[&str]) -> Vec<MassPoint> {
    let parts = exported_parts();
    let off = |name: &str| without.contains(&name);
    let mut points: Vec<MassPoint> = parts
        .iter()
        .filter(|p| !off(&p.name) && !p.carriers.iter().any(|c| off(c)))
        .map(|p| MassPoint::new(part_spec(&p.name).unwrap().mass_kg, p.centre))
        .collect();
    points.push(BALLAST);
    points.extend(fluid_points(&VehicleFluids::default(), FluidHomes::ALL));
    points
}
