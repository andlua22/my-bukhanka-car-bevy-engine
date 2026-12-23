//! Mud on the lower body: it cakes on as the wheels go through mud, and rain washes it off. The
//! paint wears an extension of the standard material that darkens it by height.

use bevy::gltf::GltfMaterialName;
use bevy::pbr::{ExtendedMaterial, MaterialExtension};
use bevy::prelude::*;
use bevy::render::render_resource::AsBindGroup;
use bevy::shader::ShaderRef;
use bevy_atmos::weather::Weather;

use super::assets::{BukhankaRegistry, DetachablePart};
use super::atmos_weather::RainReactiveSurface;
use super::drivetrain::DrivetrainState;
use super::engine_sim::EngineSimState;
use super::environment::{MudPatchZones, on_garage_pad};
use super::surface::{Surface, SurfaceState, sample};
use super::suspension_physics::SuspensionState;
use super::wheels::WHEEL_SPECS;

/// The paint material of the body, as the model names it.
const PAINT: &str = "MAT_Body_KhakiGreen";
/// Panels painted like the body that are inside the cab.
const INSIDE: [&str; 2] = ["Part_Body_EngineDoghouse", "Part_Body_RadiatorShroud"];
/// Metres of mud under the wheels that cake the van all over, and seconds of rain that wash it.
const CAKE_M: f32 = 60.0;
const WASH_S: f32 = 300.0;
/// The height the thickest mud reaches, in the van's own space.
const MUD_TOP_M: f32 = 1.15;

/// How muddy the lower body is, 0..1.
#[derive(Resource, Clone, Copy, Debug, Default)]
pub struct VanMud(pub f32);

pub fn mud_step(level: f32, mud_path_m: f32, rained_on: bool, dt: f32) -> f32 {
    let washed = if rained_on { dt / WASH_S } else { 0.0 };
    (level + mud_path_m / CAKE_M - washed).clamp(0.0, 1.0)
}

/// Whether a point of the body's skin can be splashed: the outer sides, the two ends and the
/// underside. `at` and `normal` are in vehicle space.
pub fn exposed(at: Vec3, normal: Vec3) -> bool {
    (at.x.abs() > 0.90 && normal.x * at.x.signum() > 0.3)
        || (at.z > 1.9 && normal.z > 0.3)
        || (at.z < -1.9 && normal.z < -0.3)
        || normal.y < -0.6
}

#[derive(Asset, AsBindGroup, TypePath, Clone, Debug, Default)]
pub struct BodyMud {
    /// x: the level, y: how high it reaches.
    #[uniform(100)]
    pub params: Vec4,
}

impl MaterialExtension for BodyMud {
    fn fragment_shader() -> ShaderRef {
        "shaders/body_mud.wesl".into()
    }
}

pub type PaintMaterial = ExtendedMaterial<StandardMaterial, BodyMud>;

pub struct MudPlugin;

impl Plugin for MudPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<VanMud>()
            .add_plugins(MaterialPlugin::<PaintMaterial>::default())
            .add_systems(
                Update,
                (
                    cake_the_van,
                    // After the panels are made double sided, which is copied with the paint.
                    swap_paint.after(super::assets::make_vehicle_skins_double_sided),
                    show_mud,
                )
                    .chain(),
            );
    }
}

fn cake_the_van(
    time: Res<Time>,
    sim: Res<EngineSimState>,
    weather: Res<Weather>,
    drive: Res<DrivetrainState>,
    suspension: Res<SuspensionState>,
    ground: Res<SurfaceState>,
    mud: Res<MudPatchZones>,
    registry: Res<BukhankaRegistry>,
    roots: Query<&Transform>,
    mut level: ResMut<VanMud>,
) {
    let dt = time.delta_secs();
    let mut path = 0.0;
    if let Some(root) = registry.root.and_then(|r| roots.get(r).ok()) {
        for (i, spec) in WHEEL_SPECS.iter().enumerate() {
            let wheel = &suspension.wheels[i];
            let at = root.transform_point(spec.mount_local);
            let under = sample(at.x, at.z, &ground, &mud).churned(ground.wetness);
            if wheel.grounded && wheel.installed && !on_garage_pad(at.x, at.z) && under == Surface::Mud {
                path += (drive.wheels[i].omega * spec.radius).abs() * dt / WHEEL_SPECS.len() as f32;
            }
        }
    }
    let rained_on = weather.rain > 0.05 && !on_garage_pad(sim.veh_pos.x, sim.veh_pos.z);
    let next = mud_step(level.0, path, rained_on, dt);
    if next != level.0 {
        level.0 = next;
    }
}

/// Once the van is in, gives its paint the mud layer: every vertex is told its height in the van
/// and whether it is outside, so a door that swings or comes off keeps its mud.
pub fn swap_paint(
    mut commands: Commands,
    registry: Res<BukhankaRegistry>,
    skins: Query<
        (Entity, &Mesh3d, &MeshMaterial3d<StandardMaterial>, &GltfMaterialName),
        With<RainReactiveSurface>,
    >,
    parents: Query<&ChildOf>,
    transforms: Query<&Transform>,
    parts: Query<&DetachablePart>,
    materials: Res<Assets<StandardMaterial>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut paints: ResMut<Assets<PaintMaterial>>,
    mut shared: Local<Option<Handle<PaintMaterial>>>,
    mut done: Local<bool>,
) {
    if *done || !registry.vehicle_ready {
        return;
    }
    let Some(root) = registry.root else {
        return;
    };
    *done = true;

    for (entity, mesh, material, name) in &skins {
        if name.0 != PAINT {
            continue;
        }
        // Where the mesh sits in the van, and whether it hangs on a panel of the cab.
        let (mut at, mut inside, mut cur) = (Mat4::IDENTITY, false, entity);
        for _ in 0..12 {
            if cur == root {
                break;
            }
            inside |= parts.get(cur).is_ok_and(|p| INSIDE.contains(&p.name.as_str()));
            if let Ok(tf) = transforms.get(cur) {
                at = tf.to_matrix() * at;
            }
            let Ok(parent) = parents.get(cur) else { break };
            cur = parent.parent();
        }
        let (Some(base), Some(mut skin)) = (materials.get(&material.0), meshes.get(&mesh.0).cloned()) else {
            continue;
        };
        let points = skin.attribute(Mesh::ATTRIBUTE_POSITION).and_then(|a| a.as_float3());
        let normals = skin.attribute(Mesh::ATTRIBUTE_NORMAL).and_then(|a| a.as_float3());
        let (Some(points), Some(normals)) = (points, normals) else {
            continue;
        };
        let turn = Mat3::from_mat4(at);
        let uv: Vec<[f32; 2]> = points
            .iter()
            .zip(normals)
            .map(|(&p, &n)| {
                let p = at.transform_point3(Vec3::from(p));
                let out = !inside && exposed(p, (turn * Vec3::from(n)).normalize_or_zero());
                [p.y, f32::from(u8::from(out))]
            })
            .collect();
        skin.insert_attribute(Mesh::ATTRIBUTE_UV_1, uv);
        let paint = shared
            .get_or_insert_with(|| {
                paints.add(PaintMaterial {
                    base: base.clone(),
                    extension: BodyMud { params: Vec4::new(0.0, MUD_TOP_M, 0.0, 0.0) },
                })
            })
            .clone();
        commands
            .entity(entity)
            .remove::<MeshMaterial3d<StandardMaterial>>()
            .insert((Mesh3d(meshes.add(skin)), MeshMaterial3d(paint)));
    }
}

fn show_mud(level: Res<VanMud>, mut paints: ResMut<Assets<PaintMaterial>>, mut shown: Local<f32>) {
    // Small steps are not worth re-uploading the paint, except to finish clean or caked.
    let settled = (level.0 == 0.0 || level.0 == 1.0) && level.0 != *shown;
    if !settled && (level.0 - *shown).abs() < 0.01 {
        return;
    }
    *shown = level.0;
    let ids: Vec<_> = paints.ids().collect();
    for id in ids {
        if let Some(mut paint) = paints.get_mut(id) {
            paint.extension.params.x = level.0;
        }
    }
}
