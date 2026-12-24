use avian3d::prelude::*;
use super::fluids::{FluidContainer, FluidKind, FluidServicePoint, ServicePointKind};
use bevy::asset::RenderAssetUsages;
use bevy::image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor};
use bevy::light::{
    CascadeShadowConfigBuilder, DirectionalLightShadowMap, GlobalAmbientLight, NotShadowCaster,
    PointLightShadowMap, VolumetricLight,
};
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::world_serialization::WorldInstanceReady;
use bevy_atmos::AtmosSun;
use bevy_atmos::wet::{Wet, WetMaterial};

use super::i18n::LocKey;
use super::surface::SurfaceState;

/// The sides of the sun's and of a lamp's shadow map, in texels. The lower graphics halves them.
pub const SUN_SHADOW_PX: usize = 4096;
pub const LAMP_SHADOW_PX: usize = 2048;

/// `Garage_PartsShelf` boards and their posts on the right wall. `shelf_items` lays the spares on them.
pub const SHELF_SIZE: Vec3 = Vec3::new(0.68, 0.04, 3.8);
pub const SHELF_CENTRE_XZ: Vec2 = Vec2::new(4.42, -1.0);
pub const SHELF_HEIGHTS: [f32; 4] = [0.45, 1.05, 1.65, 2.25];
/// Where the open drum for waste stands, its middle.
const WASTE_DRUM: Vec3 = Vec3::new(3.95, 0.44, -4.35);
pub const SHELF_POST_SIZE: Vec3 = Vec3::new(0.05, 2.40, 0.05);
pub const SHELF_POST_X: [f32; 2] = [4.10, 4.74];
pub const SHELF_POST_Z: [f32; 3] = [-2.85, -1.0, 0.85];
/// Inner face of `Garage_Wall_Right`.
pub const RIGHT_WALL_FACE_X: f32 = 4.85;

/// Garage shop overhead light state toggled by wall switch or Pause menu.
#[derive(Resource, Clone, Copy, Debug)]
pub struct GarageLightsState {
    pub on: bool,
}

impl Default for GarageLightsState {
    fn default() -> Self {
        Self { on: true }
    }
}

/// Interactive garage light marker carrying its nominal physical intensity (lumens).
#[derive(Component, Clone, Copy)]
pub struct ShopLampLight {
    pub base_intensity: f32,
}

#[derive(Component)]
pub struct ShopLampBulb;

/// Marker on spawned workshop lamp GLB roots so their cages/shades never block their own light.
#[derive(Component)]
pub struct WorkshopLampModel {
    pub is_tube: bool,
    pub is_halogen: bool,
}

/// Cached emissive material + base HDR color on lamp bulbs/tubes/halogen bars for wall-switch toggle.
#[derive(Component, Clone, Copy)]
pub struct LampEmissiveSurface {
    pub base_emissive: LinearRgba,
}

/// Wall switch toggle marker for garage ceiling lamps.
#[derive(Component)]
pub struct GarageLightSwitch;

/// Hinged double garage gate marker (`is_open` swung outward).
#[derive(Component, Clone, Copy)]
pub struct GarageGate {
    pub closed_rot: Quat,
    pub open_angle: f32,
    pub progress: f32,
    pub is_open: bool,
}

/// What the crosshair finds of a hook: the ring, and the room below it where a hung lamp is, which
/// is taken down through the hook. The hook lies turned, so that its +Z is down.
pub fn lamp_hook_collider() -> Collider {
    Collider::compound(vec![
        (Vec3::ZERO, Quat::IDENTITY, Collider::sphere(0.10)),
        (Vec3::new(0.0, 0.0, 0.15), Quat::IDENTITY, Collider::cuboid(0.12, 0.12, 0.30)),
    ])
}

/// Predefined hooks where `Tool_WorkLamp` can be physically hung.
#[derive(Component, Clone, Copy)]
pub struct WorkLampHook {
    pub label: LocKey,
    pub occupied: Option<Entity>,
}

/// Soft mud patch descriptor used by 4x4 tire drag & mud spray VFX.
#[derive(Resource, Default, Clone)]
pub struct MudPatchZones {
    pub zones: Vec<(Vec2, f32)>,
}

/// The garage and the concrete apron in front of it: flat, and counted as sheltered.
pub fn on_garage_pad(x: f32, z: f32) -> bool {
    x.abs() < 6.4 && z > -6.6 && z < 12.2
}

/// Snow cover over the yard's vertex colours.
#[derive(Component)]
struct SnowCover {
    bare: Vec<[f32; 4]>,
    /// The cover drawn now, in twentieths.
    shown: u8,
}

/// What the terrain's vertex colour becomes under `depth` metres of snow. 10 cm hides the ground;
/// thinner snow leaves the mud showing, as it does for the tyres.
fn snowed(bare: [f32; 4], mud: f32, depth: f32) -> [f32; 4] {
    let mut cover = (depth / 0.10).clamp(0.0, 1.0);
    if depth < 0.10 {
        cover *= 1.0 - (mud * 3.0).min(1.0);
    }
    // Brighter than white so that the soil texture under it still reads as snow.
    let snow = [1.20, 1.28, 1.42, 1.0];
    std::array::from_fn(|i| bare[i] + (snow[i] - bare[i]) * cover)
}

/// Repaints the terrain when the snow has changed by a twentieth. The collider is left alone.
fn lay_snow_on_terrain(
    surface: Res<SurfaceState>,
    mud: Res<MudPatchZones>,
    mut terrain: Query<(&Mesh3d, &mut SnowCover)>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    let shown = (surface.snow_depth / 0.10 * 20.0).round().min(20.0) as u8;
    for (handle, mut cover) in &mut terrain {
        if cover.shown == shown {
            continue;
        }
        cover.shown = shown;
        let Some(mut mesh) = meshes.get_mut(&handle.0) else { continue };
        let depth = shown as f32 / 20.0 * 0.10;
        let colours: Vec<[f32; 4]> = mesh
            .attribute(Mesh::ATTRIBUTE_POSITION)
            .and_then(|a| a.as_float3())
            .expect("terrain positions")
            .iter()
            .zip(&cover.bare)
            .map(|(p, &bare)| snowed(bare, is_in_mud(p[0], p[2], &mud), depth))
            .collect();
        mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, colours);
    }
}

/// Exact world-space height query matching the uneven outdoor terrain & pit cutout.
pub fn terrain_height_at(x: f32, z: f32) -> f32 {
    // Keep the garage interior, inspection pit apron, and driveway completely flat.
    if on_garage_pad(x, z) {
        return 0.0;
    }

    // Smooth blend distance away from the flat concrete apron & garage rectangle.
    let dx = (x.abs() - 6.4).max(0.0);
    let dz = if z < -6.6 {
        -6.6 - z
    } else if z > 12.2 {
        z - 12.2
    } else {
        0.0
    };
    let pad_dist = (dx * dx + dz * dz).sqrt();
    let blend = (pad_dist / 8.0).clamp(0.0, 1.0);
    let smooth_blend = blend * blend * (3.0 - 2.0 * blend);

    // Winding dirt road centerline extending +Z from the garage apron.
    let road_cx = ((z - 12.0).max(0.0) * 0.055).sin() * 6.5;
    let dist_from_road = (x - road_cx).abs();
    let in_road = (1.0 - ((dist_from_road - 2.4) / 2.2).clamp(0.0, 1.0)).clamp(0.0, 1.0);

    // Rolling countryside hills away from the garage.
    let hills = (x * 0.045).sin() * (z * 0.038).cos() * 2.2
        + ((x * 0.09 + 1.2).cos() * (z * 0.075).sin()) * 0.95
        + ((x * 0.21).sin() + (z * 0.19).cos()) * 0.18;

    // Dedicated 4x4 hill-climb test ridge beyond Z = 28 m.
    let test_hill = if z > 24.0 && z < 66.0 {
        let t = ((z - 24.0) / 42.0).clamp(0.0, 1.0);
        let arch = (t * std::f32::consts::PI).sin();
        let lateral = (1.0 - (dist_from_road / 12.0).clamp(0.0, 1.0)).max(0.0);
        arch * arch * 3.1 * lateral
    } else {
        0.0
    };

    // Dual wheel ruts carved down the dirt road (1.44 m track matches UAZ-452!).
    let rut_l = (-((dist_from_road - 0.72) / 0.28).powi(2)).exp();
    let rut_r = (-((dist_from_road + 0.72) / 0.28).powi(2)).exp();
    let road_ruts = -0.14 * (rut_l + rut_r) * in_road;

    // Gentle mud dips on the track, sloping over a metre at their edges.
    let mud_dip = [(0.8, 22.0, 4.5), (5.6, 44.0, 5.0), (-14.0, 32.0, 5.5)]
        .into_iter()
        .map(|(cx, cz, radius)| {
            let past_edge = Vec2::new(x - cx, z - cz).length() - radius;
            -0.18 * (1.0 - smooth_step(-0.5, 0.5, past_edge))
        })
        .fold(0.0, f32::min);

    let base_h = hills * (1.0 - in_road * 0.55) + test_hill + road_ruts + mud_dip;
    base_h * smooth_blend
}

/// Checks whether a world XZ point sits inside a soft high-drag mud patch.
pub fn is_in_mud(x: f32, z: f32, mud: &MudPatchZones) -> f32 {
    let p = Vec2::new(x, z);
    let mut worst = 0.0_f32;
    for &(center, radius) in &mud.zones {
        let d = (p - center).length();
        if d < radius {
            let f = 1.0 - (d / radius).clamp(0.0, 1.0);
            worst = worst.max(f);
        }
    }
    worst
}

/// Detailed Soviet brick/concrete garage with recessed inspection pit, stairs, hinged gates,
/// workbench, parts shelves, toggleable shop lights, and uneven outdoor 4x4 dirt yard.
pub struct EnvironmentPlugin;

impl Plugin for EnvironmentPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(DirectionalLightShadowMap { size: SUN_SHADOW_PX })
            .insert_resource(PointLightShadowMap { size: LAMP_SHADOW_PX })
            .insert_resource(GlobalAmbientLight {
                color: Color::srgb(0.74, 0.80, 0.88),
                brightness: 95.0,
                ..default()
            })
            .init_resource::<GarageLightsState>()
            .insert_resource(MudPatchZones {
                zones: vec![
                    (Vec2::new(0.8, 22.0), 4.6),
                    (Vec2::new(5.6, 44.0), 5.2),
                    (Vec2::new(-14.0, 32.0), 5.8),
                ],
            })
            .add_systems(Startup, setup_garage_and_yard)
            .add_observer(on_workshop_lamp_ready)
            .add_systems(Update, (animate_garage_gates, sync_shop_lights, lay_snow_on_terrain));
    }
}

struct PbrTileSet {
    albedo: Handle<Image>,
    normal: Handle<Image>,
    roughness: Handle<Image>,
}

fn hash2(x: i32, y: i32, seed: u32) -> f32 {
    let mut n = (x.wrapping_mul(374761393))
        .wrapping_add(y.wrapping_mul(668265263))
        .wrapping_add(seed.wrapping_mul(1442695041) as i32) as u32;
    n = (n ^ (n >> 13)).wrapping_mul(1274126177);
    n ^= n >> 16;
    (n as f32) / (u32::MAX as f32)
}

fn vnoise_tile(u: f32, v: f32, freq: i32, seed: u32) -> f32 {
    let x = u * freq as f32;
    let y = v * freq as f32;
    let ix = x.floor() as i32;
    let iy = y.floor() as i32;
    let fx = x - x.floor();
    let fy = y - y.floor();
    let sx = fx * fx * (3.0 - 2.0 * fx);
    let sy = fy * fy * (3.0 - 2.0 * fy);
    let wrap = |c: i32| ((c % freq) + freq) % freq;
    let a = hash2(wrap(ix), wrap(iy), seed);
    let b = hash2(wrap(ix + 1), wrap(iy), seed);
    let c = hash2(wrap(ix), wrap(iy + 1), seed);
    let d = hash2(wrap(ix + 1), wrap(iy + 1), seed);
    (a * (1.0 - sx) + b * sx) * (1.0 - sy) + (c * (1.0 - sx) + d * sx) * sy
}

fn fbm_tile(u: f32, v: f32, seed: u32) -> f32 {
    vnoise_tile(u, v, 4, seed) * 0.50
        + vnoise_tile(u, v, 8, seed + 17) * 0.28
        + vnoise_tile(u, v, 16, seed + 43) * 0.14
        + vnoise_tile(u, v, 32, seed + 91) * 0.08
}

const OIL_ROUGHNESS: f32 = 0.25;
/// Metres of floor that one concrete tile covers.
const CONCRETE_TILE_M: f32 = 2.2;

/// A concrete box textured by where it stands, so the slabs share one pattern at one scale.
fn concrete_box(size: Vec3, centre: Vec3) -> Mesh {
    let mut mesh = Mesh::from(Cuboid::from_size(size));
    let at = |id| mesh.attribute(id).and_then(|a| a.as_float3()).expect("cuboid vertices");
    let uvs: Vec<[f32; 2]> = at(Mesh::ATTRIBUTE_POSITION)
        .iter()
        .zip(at(Mesh::ATTRIBUTE_NORMAL))
        .map(|(p, n)| {
            let p = Vec3::from(*p) + centre;
            let flat = if n[1].abs() > 0.5 {
                p.xz()
            } else if n[0].abs() > 0.5 {
                p.zy()
            } else {
                p.xy()
            };
            (flat / CONCRETE_TILE_M).to_array()
        })
        .collect();
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, uvs);
    with_tangents(mesh)
}

/// 0..1: how deep into a crack this point of the tile is. Cracks follow the edges of jagged cells,
/// and only where a slow noise lets them show, so they start and stop.
fn crack_at(u: f32, v: f32) -> f32 {
    const CELLS: i32 = 4;
    let warp = |seed| (fbm_tile(u, v, seed) - 0.5) * 0.10 + (vnoise_tile(u, v, 48, seed + 5) - 0.5) * 0.014;
    let p = Vec2::new(u + warp(1801), v + warp(1847)) * CELLS as f32;
    let cell = p.floor().as_ivec2();
    let (mut first, mut second) = (f32::MAX, f32::MAX);
    for dy in -1..=1 {
        for dx in -1..=1 {
            let c = cell + IVec2::new(dx, dy);
            let (wx, wy) = (c.x.rem_euclid(CELLS), c.y.rem_euclid(CELLS));
            let seed_point = c.as_vec2() + Vec2::new(hash2(wx, wy, 1861), hash2(wx, wy, 1867));
            let d = p.distance(seed_point);
            if d < first {
                (first, second) = (d, first);
            } else {
                second = second.min(d);
            }
        }
    }
    (1.0 - smooth_step(0.006, 0.022, second - first)) * smooth_step(0.55, 0.68, vnoise_tile(u, v, 5, 1871))
}

/// A flat strip lying on the floor from `from` to `to` (world x, z), its texture repeating every
/// `repeat_m` along it. `fade` is the length over which each end fades out.
fn floor_strip(from: Vec2, to: Vec2, width: f32, repeat_m: f32, fade: (f32, f32)) -> Mesh {
    let length = from.distance(to);
    let along = (to - from) / length;
    let across = Vec2::new(along.y, -along.x) * width * 0.5;
    let rows = [(0.0, fade.0 == 0.0), (fade.0, true), (length - fade.1, true), (length, fade.1 == 0.0)];
    let (mut positions, mut uvs, mut colors) = (Vec::new(), Vec::new(), Vec::new());
    for (at, solid) in rows {
        for (side, u) in [(-1.0, 0.0), (1.0, 1.0)] {
            let p = from + along * at + across * side;
            positions.push([p.x, 0.0, p.y]);
            uvs.push([u, at / repeat_m]);
            colors.push([1.0, 1.0, 1.0, if solid { 1.0 } else { 0.0 }]);
        }
    }
    let indices: Vec<u32> = (0..3).flat_map(|r| [0, 2, 1, 1, 2, 3].map(|i| i + r * 2)).collect();
    Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0, 1.0, 0.0]; 8])
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uvs)
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colors)
        .with_inserted_indices(Indices::U32(indices))
}

fn rgba_tile(sample: impl Fn(f32, f32) -> [f32; 4]) -> Vec<u8> {
    const PX: u32 = 256;
    (0..PX * PX)
        .flat_map(|i| {
            let (u, v) = ((i % PX) as f32 / PX as f32, (i / PX) as f32 / PX as f32);
            sample(u, v).map(|c| (c.clamp(0.0, 1.0) * 255.0) as u8)
        })
        .collect()
}

fn smooth_step(from: f32, to: f32, x: f32) -> f32 {
    let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// What use leaves on the concrete: tyre marks beside the pit and out over the apron, dropped oil
/// and scuffed pit edges. Alpha quads a few millimetres up, without colliders.
fn spawn_floor_wear(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    wet_mats: &mut Assets<WetMaterial>,
    images: &mut Assets<Image>,
) {
    let stain = images.add(make_image(256, rgba_tile(|u, v| {
        let n = fbm_tile(u, v, 1709);
        let d = Vec2::new(u - 0.5, v - 0.5).length() * 2.0;
        let blot = 1.0 - smooth_step(0.45, 0.95, d + (n - 0.5) * 1.1);
        [0.075, 0.062, 0.048, blot * (0.62 + n * 0.4)]
    }), MapKind::Colour));
    let tread = images.add(make_image(256, rgba_tile(|u, v| {
        let off_centre = (u - 0.5).abs();
        let block = (v * 6.0 + off_centre * 1.6).fract() < 0.6;
        let grit = 0.55 + vnoise_tile(u, v, 24, 1721) * 0.9;
        let strength = if block { 0.50 } else { 0.16 };
        [0.07, 0.065, 0.058, (1.0 - smooth_step(0.34, 0.5, off_centre)) * strength * grit]
    }), MapKind::Colour));
    let scuff = images.add(make_image(256, rgba_tile(|u, v| {
        let n = fbm_tile(u, v, 1733);
        let chipped = smooth_step(0.56, 0.66, n + vnoise_tile(u, v, 48, 1741) * 0.18);
        let tone = 0.10 + chipped * 0.52;
        let reach = 1.0 - smooth_step(0.25, 1.0, u + (n - 0.5) * 0.8);
        [tone, tone * 0.96, tone * 0.90, reach * (0.35 + chipped * 0.55)]
    }), MapKind::Colour));

    let mut material = |texture: &Handle<Image>, roughness: f32, outdoors: bool| {
        wet_mats.add(WetMaterial {
            base: StandardMaterial {
                base_color_texture: Some(texture.clone()),
                alpha_mode: AlphaMode::Blend,
                perceptual_roughness: roughness,
                ..default()
            },
            extension: if outdoors { Wet::ground() } else { Wet::new(0.0, 0.0) },
        })
    };
    let oil = [material(&stain, OIL_ROUGHNESS, false), material(&stain, OIL_ROUGHNESS, true)];
    let marks = [material(&tread, 0.70, false), material(&tread, 0.70, true)];
    let wear = material(&scuff, 0.55, false);

    let mut lay = |mesh: Mesh, material: &Handle<WetMaterial>, height: f32| {
        commands.spawn((
            Name::new("Garage_FloorWear"),
            Mesh3d(meshes.add(mesh)),
            MeshMaterial3d(material.clone()),
            NotShadowCaster,
            Transform::from_xyz(0.0, height, 0.0),
        ));
    };
    // Heights clear the slabs (top at 0), the pit walls (0.01) and the apron (0.005).
    for x in [-0.80_f32, 0.80] {
        lay(floor_strip(Vec2::new(x, -3.4), Vec2::new(x, 4.9), 0.21, 1.2, (1.4, 0.0)), &marks[0], 0.002);
        lay(floor_strip(Vec2::new(x, 4.9), Vec2::new(x, 12.1), 0.21, 1.2, (0.0, 1.8)), &marks[1], 0.007);
    }
    // Each runs so that the texture's solid side is the pit side.
    lay(floor_strip(Vec2::new(0.73, -3.9), Vec2::new(0.73, 2.9), 0.28, 1.5, (0.3, 0.3)), &wear, 0.0115);
    lay(floor_strip(Vec2::new(-0.73, 2.9), Vec2::new(-0.73, -3.9), 0.28, 1.5, (0.3, 0.3)), &wear, 0.0115);
    for &(x, z, radius, turn) in &[
        (-1.25_f32, 0.9_f32, 0.34_f32, 0.4_f32),
        (1.30, -1.55, 0.27, 2.1),
        (-2.35, -3.35, 0.22, 4.0),
        (3.40, -3.15, 0.44, 1.2),
        (1.55, 3.55, 0.19, 5.3),
        (-1.45, 7.8, 0.46, 3.1),
        (0.95, 9.6, 0.30, 0.9),
    ] {
        let half = Vec2::from_angle(turn) * radius;
        let centre = Vec2::new(x, z);
        let outdoors = z > 4.9;
        let mesh = floor_strip(centre - half, centre + half, radius * 2.0, radius * 2.0, (0.0, 0.0));
        lay(mesh, &oil[outdoors as usize], if outdoors { 0.0075 } else { 0.0025 });
    }
}

/// Size of the concrete, dirt and brick tiles. `normal_strength` is given for a 256 px tile.
const TILE_PX: u32 = 1024;

#[derive(Clone, Copy, PartialEq)]
enum MapKind {
    Colour,
    Normal,
    Data,
}

/// The half-size level of a square RGBA8 map. Colour is averaged as light, not as sRGB bytes, and
/// normals are renormalised, so distant ground keeps its brightness and its lighting.
fn half_level(size: usize, src: &[u8], kind: MapKind, to_linear: &[f32; 256]) -> Vec<u8> {
    let half = size / 2;
    let mut out = Vec::with_capacity(half * half * 4);
    for y in 0..half {
        for x in 0..half {
            let at = |dx: usize, dy: usize| &src[((y * 2 + dy) * size + x * 2 + dx) * 4..][..4];
            let quad = [at(0, 0), at(1, 0), at(0, 1), at(1, 1)];
            let mean = |c: usize| quad.iter().map(|p| p[c] as f32).sum::<f32>() * 0.25;
            let rgb = match kind {
                MapKind::Data => [mean(0), mean(1), mean(2)],
                MapKind::Colour => std::array::from_fn(|c| {
                    let light = quad.iter().map(|p| to_linear[p[c] as usize]).sum::<f32>() * 0.25;
                    let srgb = if light <= 0.003_130_8 {
                        light * 12.92
                    } else {
                        1.055 * light.powf(1.0 / 2.4) - 0.055
                    };
                    srgb * 255.0
                }),
                MapKind::Normal => {
                    let n = Vec3::from_array(std::array::from_fn(|c| mean(c) / 127.5 - 1.0)).normalize_or(Vec3::Z);
                    ((n + Vec3::ONE) * 127.5).to_array()
                }
            };
            out.extend(rgb.map(|c| c.round().clamp(0.0, 255.0) as u8));
            out.push(mean(3).round() as u8);
        }
    }
    out
}

/// A repeating map with its whole mip chain, sampled with 8x anisotropy.
fn make_image(size: u32, data: Vec<u8>, kind: MapKind) -> Image {
    let fmt = if kind == MapKind::Colour {
        TextureFormat::Rgba8UnormSrgb
    } else {
        TextureFormat::Rgba8Unorm
    };
    let to_linear: [f32; 256] = std::array::from_fn(|i| {
        let c = i as f32 / 255.0;
        if c <= 0.040_45 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
    });
    let mut level = data.clone();
    let mut chain = Vec::new();
    let mut side = size as usize;
    while side > 1 {
        level = half_level(side, &level, kind, &to_linear);
        chain.extend_from_slice(&level);
        side /= 2;
    }
    let mut img = Image::new(
        Extent3d {
            width: size,
            height: size,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        fmt,
        RenderAssetUsages::RENDER_WORLD,
    );
    img.texture_descriptor.mip_level_count = size.ilog2() + 1;
    img.data.as_mut().expect("just made from bytes").append(&mut chain);
    img.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::Repeat,
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        mipmap_filter: ImageFilterMode::Linear,
        anisotropy_clamp: 8,
        ..default()
    });
    img
}

fn make_pbr_tiles(
    images: &mut Assets<Image>,
    size: u32,
    seed: u32,
    normal_strength: f32,
    sample_fn: impl Fn(f32, f32) -> ([f32; 3], f32, f32) + Sync,
) -> PbrTileSet {
    let n = size as usize;
    // Heights change less from one texel to the next on a finer tile.
    let normal_strength = normal_strength * size as f32 / 256.0;
    let mut albedo_buf = Vec::with_capacity(n * n * 4);
    let mut rough_buf = Vec::with_capacity(n * n * 4);
    let mut heights = vec![0.0_f32; n * n];

    // Rows are independent, and a 1024 px tile on one core costs over a second at startup.
    let mut samples = vec![([0.0_f32; 3], 0.0_f32, 0.0_f32); n * n];
    let threads = std::thread::available_parallelism().map_or(1, |t| t.get());
    let rows = n.div_ceil(threads);
    std::thread::scope(|scope| {
        for (chunk, out) in samples.chunks_mut(rows * n).enumerate() {
            let sample_fn = &sample_fn;
            scope.spawn(move || {
                for (i, sample) in out.iter_mut().enumerate() {
                    let (x, y) = (i % n, chunk * rows + i / n);
                    *sample = sample_fn(x as f32 / size as f32, y as f32 / size as f32);
                }
            });
        }
    });
    for (i, (rgb, rough, h)) in samples.into_iter().enumerate() {
        heights[i] = h;
        albedo_buf.extend_from_slice(&[
            (rgb[0].clamp(0.0, 1.0) * 255.0) as u8,
            (rgb[1].clamp(0.0, 1.0) * 255.0) as u8,
            (rgb[2].clamp(0.0, 1.0) * 255.0) as u8,
            255,
        ]);
        let rv = (rough.clamp(0.04, 1.0) * 255.0) as u8;
        rough_buf.extend_from_slice(&[255, rv, 0, 255]); // glTF metallic-roughness channel G = roughness
    }

    let mut norm_buf = Vec::with_capacity(n * n * 4);
    for y in 0..n {
        for x in 0..n {
            let xm = (x + n - 1) % n;
            let xp = (x + 1) % n;
            let ym = (y + n - 1) % n;
            let yp = (y + 1) % n;
            let dx = (heights[y * n + xp] - heights[y * n + xm]) * normal_strength;
            let dy = (heights[yp * n + x] - heights[ym * n + x]) * normal_strength;
            let v = Vec3::new(-dx, -dy, 1.0).normalize();
            norm_buf.extend_from_slice(&[
                ((v.x * 0.5 + 0.5) * 255.0) as u8,
                ((v.y * 0.5 + 0.5) * 255.0) as u8,
                ((v.z * 0.5 + 0.5) * 255.0) as u8,
                255,
            ]);
        }
    }

    let _ = seed;
    PbrTileSet {
        albedo: images.add(make_image(size, albedo_buf, MapKind::Colour)),
        normal: images.add(make_image(size, norm_buf, MapKind::Normal)),
        roughness: images.add(make_image(size, rough_buf, MapKind::Data)),
    }
}

/// Grid lines through every breakpoint, each stretch cut into equal cells no longer than its step.
fn grid_lines(breaks: &[f32], step: impl Fn(f32) -> f32) -> Vec<f32> {
    let mut lines = vec![breaks[0]];
    for pair in breaks.windows(2) {
        let (from, to) = (pair[0], pair[1]);
        let cells = ((to - from) / step((from + to) * 0.5) - 1e-3).ceil().max(1.0) as usize;
        lines.extend((1..=cells).map(|i| if i == cells { to } else { from + (to - from) * i as f32 / cells as f32 }));
    }
    lines
}

/// The outdoor ground, also used as its collider. Cells are fine where the ruts are (16 cm across
/// the track, 25 cm along it) and 3 m elsewhere; lines at the walls keep the drop into the hollow
/// under the garage out of sight.
pub fn build_terrain_mesh(mud: &MudPatchZones) -> Mesh {
    const HALF: f32 = 115.0;
    let xs = grid_lines(&[-HALF, -11.0, -6.4, -5.0, -4.9, 4.9, 5.0, 6.4, 11.0, HALF], |x| {
        if x.abs() < 11.0 { 0.16 } else { 3.0 }
    });
    let zs = grid_lines(&[-HALF, -6.6, -5.2, -5.1, 4.8, 4.9, 12.0, 12.2, 70.0, HALF], |z| {
        if z > 12.0 && z < 70.0 { 0.25 } else { 3.0 }
    });

    let mut positions = Vec::with_capacity(xs.len() * zs.len());
    let mut uvs = Vec::with_capacity(xs.len() * zs.len());
    let mut colors = Vec::with_capacity(xs.len() * zs.len());
    let mut indices = Vec::with_capacity((xs.len() - 1) * (zs.len() - 1) * 6);

    for &z in &zs {
        for &x in &xs {
            let mut y = terrain_height_at(x, z);
            // Hollow out below the garage inspection pit so terrain never seals the pit opening.
            if x.abs() < 4.95 && z > -5.15 && z < 4.85 {
                y = -2.25;
            }
            positions.push([x, y, z]);
            uvs.push([x * 0.14, z * 0.14]);

            // Vertex tinting blends grass -> dirt road -> dark damp mud patches.
            let road_cx = ((z - 12.0).max(0.0) * 0.055).sin() * 6.5;
            let dist_road = (x - road_cx).abs();
            let road_f = (1.0 - ((dist_road - 2.3) / 2.6).clamp(0.0, 1.0)).clamp(0.0, 1.0);
            let mud_f = is_in_mud(x, z, mud);

            let grass = Vec3::new(0.46, 0.50, 0.34);
            let dirt = Vec3::new(0.56, 0.45, 0.33);
            let mud_col = Vec3::new(0.24, 0.19, 0.14);
            let c = grass.lerp(dirt, road_f).lerp(mud_col, mud_f * 0.9);
            colors.push([c.x, c.y, c.z, 1.0]);
        }
    }

    let stride = xs.len();
    for iz in 0..zs.len() - 1 {
        for ix in 0..xs.len() - 1 {
            let i0 = (iz * stride + ix) as u32;
            let i1 = i0 + 1;
            let i2 = i0 + stride as u32;
            let i3 = i2 + 1;
            indices.extend_from_slice(&[i0, i2, i1, i1, i2, i3]);
        }
    }

    let mut mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default());
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, positions);
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, uvs);
    mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, colors);
    mesh.insert_indices(Indices::U32(indices));
    mesh.compute_normals();
    mesh
}

/// Bevy ignores a normal map without a word on a mesh that has no tangents.
fn with_tangents(mesh: impl Into<Mesh>) -> Mesh {
    mesh.into()
        .with_generated_tangents()
        .expect("indexed triangles with normals and UVs")
}

fn setup_garage_and_yard(
    mut commands: Commands,
    asset_server: Res<AssetServer>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut std_mats: ResMut<Assets<StandardMaterial>>,
    mut wet_mats: ResMut<Assets<WetMaterial>>,
    mut images: ResMut<Assets<Image>>,
    mud: Res<MudPatchZones>,
) {
    // Directional sun controlled by bevy_atmos TimeOfDay (`AtmosSun`).
    commands.spawn((
        Name::new("Sun_DirectionalLight"),
        AtmosSun,
        DirectionalLight {
            color: Color::srgb(1.0, 0.95, 0.85),
            illuminance: 22_000.0,
            shadow_maps_enabled: true,
            contact_shadows_enabled: true,
            shadow_depth_bias: 0.025,
            shadow_normal_bias: 1.5,
            ..default()
        },
        VolumetricLight,
        CascadeShadowConfigBuilder {
            num_cascades: 4,
            minimum_distance: 0.15,
            maximum_distance: 110.0,
            first_cascade_far_bound: 9.5,
            overlap_proportion: 0.2,
            ..default()
        }
        .build(),
        Transform::from_xyz(18.0, 16.0, 20.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));

    // Procedural tileable PBR maps (albedo + normal + roughness).
    let concrete_tiles = make_pbr_tiles(&mut images, TILE_PX, 101, 2.2, |u, v| {
        let grain = vnoise_tile(u, v, 256, 1201) - 0.5;
        let base = fbm_tile(u, v, 101) + grain * 0.10;
        let crack_dark = 1.0 - 0.52 * crack_at(u, v);
        let oil_blotch = ((fbm_tile(u + 0.17, v + 0.31, 709) - 0.62) * 3.8).clamp(0.0, 1.0);
        let g = (0.37 + base * 0.14) * crack_dark * (1.0 - oil_blotch * 0.55);
        let rough = (0.86 - oil_blotch * (0.86 - OIL_ROUGHNESS) + (1.0 - crack_dark) * 0.12).clamp(OIL_ROUGHNESS, 0.96);
        ([g, g * 0.98, g * 0.94], rough, base * crack_dark)
    });
    let brick_tiles = make_pbr_tiles(&mut images, TILE_PX, 202, 3.6, |u, v| {
        let rows = 8.0;
        let cols = 4.0;
        let ry = (v * rows).floor();
        let fy = (v * rows).fract();
        let offset = if (ry as i32) % 2 == 0 { 0.0 } else { 0.5 };
        let fx = (u * cols + offset).fract();
        let mortar = fx < 0.045 || fy < 0.095;
        let n = fbm_tile(u, v, 202) + (vnoise_tile(u, v, 256, 1202) - 0.5) * 0.10;
        if mortar {
            ([0.42 + n * 0.08, 0.40 + n * 0.07, 0.37 + n * 0.06], 0.95, 0.15)
        } else {
            let brick_var = hash2((u * cols + offset).floor() as i32, ry as i32, 331) * 0.14;
            ([0.45 + brick_var + n * 0.08, 0.28 + brick_var * 0.55 + n * 0.06, 0.21 + brick_var * 0.4], 0.88, 0.82 + n * 0.18)
        }
    });
    let dirt_tiles = make_pbr_tiles(&mut images, TILE_PX, 303, 3.1, |u, v| {
        let n = fbm_tile(u, v, 303) + (vnoise_tile(u, v, 256, 1303) - 0.5) * 0.12;
        let pebble = vnoise_tile(u, v, 40, 887);
        let h = n * 0.72 + pebble * 0.28;
        let r = 0.62 + h * 0.22;
        let g = 0.59 + h * 0.21;
        let b = 0.54 + h * 0.19;
        let rough = 0.93 - (pebble > 0.78) as u32 as f32 * 0.18;
        ([r, g, b], rough, h)
    });
    let wood_tiles = make_pbr_tiles(&mut images, 256, 404, 1.9, |u, v| {
        let plank_seam = ((v * 6.0).fract() < 0.04) as u32 as f32;
        let grain = ((u * 26.0 + fbm_tile(u, v, 404) * 5.0).sin() * 0.5 + 0.5) * 0.18;
        let base = 0.30 + grain;
        let stain = (1.0 - plank_seam * 0.55) * (0.85 + fbm_tile(u + 0.2, v, 913) * 0.25);
        ([base * 1.15 * stain, base * 0.78 * stain, base * 0.46 * stain], 0.80 - plank_seam * 0.08, grain * (1.0 - plank_seam * 0.8))
    });
    let metal_tiles = make_pbr_tiles(&mut images, 128, 505, 1.6, |u, v| {
        let corr = (u * std::f32::consts::TAU * 8.0).sin() * 0.5 + 0.5;
        let grime = fbm_tile(u, v, 505);
        let c = 0.24 + grime * 0.12;
        ([c * 0.88, c * 0.95, c * 0.82], 0.54 + grime * 0.28, corr)
    });

    let terrain_mat = wet_mats.add(WetMaterial {
        base: StandardMaterial {
            base_color: Color::WHITE,
            base_color_texture: Some(dirt_tiles.albedo),
            normal_map_texture: Some(dirt_tiles.normal),
            metallic_roughness_texture: Some(dirt_tiles.roughness),
            perceptual_roughness: 0.92,
            metallic: 0.0,
            ..default()
        },
        extension: Wet::ground(),
    });
    let apron_mat = wet_mats.add(WetMaterial {
        base: StandardMaterial {
            base_color_texture: Some(concrete_tiles.albedo.clone()),
            normal_map_texture: Some(concrete_tiles.normal.clone()),
            metallic_roughness_texture: Some(concrete_tiles.roughness.clone()),
            perceptual_roughness: 0.86,
            metallic: 0.02,
            ..default()
        },
        extension: Wet::ground(),
    });
    let interior_floor_mat = wet_mats.add(WetMaterial {
        base: StandardMaterial {
            base_color_texture: Some(concrete_tiles.albedo),
            normal_map_texture: Some(concrete_tiles.normal),
            metallic_roughness_texture: Some(concrete_tiles.roughness),
            perceptual_roughness: 0.84,
            metallic: 0.04,
            ..default()
        },
        extension: Wet::new(0.0, 0.0), // Dry under roof!
    });
    let brick_mat = wet_mats.add(WetMaterial {
        base: StandardMaterial {
            base_color_texture: Some(brick_tiles.albedo),
            normal_map_texture: Some(brick_tiles.normal),
            metallic_roughness_texture: Some(brick_tiles.roughness),
            perceptual_roughness: 0.90,
            metallic: 0.0,
            uv_transform: bevy::math::Affine2::from_scale(Vec2::new(3.0, 1.8)),
            ..default()
        },
        extension: Wet::new(0.65, 0.0),
    });
    let wood_mat = std_mats.add(StandardMaterial {
        base_color_texture: Some(wood_tiles.albedo),
        normal_map_texture: Some(wood_tiles.normal),
        metallic_roughness_texture: Some(wood_tiles.roughness),
        perceptual_roughness: 0.82,
        metallic: 0.0,
        ..default()
    });
    let gate_mat = wet_mats.add(WetMaterial {
        base: StandardMaterial {
            base_color_texture: Some(metal_tiles.albedo),
            normal_map_texture: Some(metal_tiles.normal),
            metallic_roughness_texture: Some(metal_tiles.roughness),
            metallic: 0.65,
            perceptual_roughness: 0.56,
            clearcoat: 0.25,
            ..default()
        },
        extension: Wet::surface(),
    });
    let steel_dark_mat = std_mats.add(StandardMaterial {
        base_color: Color::srgb(0.14, 0.15, 0.16),
        perceptual_roughness: 0.58,
        metallic: 0.82,
        ..default()
    });
    let pit_curb_mat = std_mats.add(StandardMaterial {
        base_color: Color::srgb(0.66, 0.52, 0.14),
        perceptual_roughness: 0.68,
        metallic: 0.35,
        ..default()
    });
    let drum_red_mat = std_mats.add(StandardMaterial {
        base_color: Color::srgb(0.42, 0.13, 0.10),
        perceptual_roughness: 0.58,
        metallic: 0.48,
        ..default()
    });
    let roof_mat = wet_mats.add(WetMaterial {
        base: StandardMaterial {
            base_color: Color::srgb(0.22, 0.23, 0.24),
            perceptual_roughness: 0.78,
            metallic: 0.35,
            ..default()
        },
        extension: Wet::surface(),
    });
    let switch_mat = std_mats.add(StandardMaterial {
        base_color: Color::srgb(0.78, 0.76, 0.68),
        perceptual_roughness: 0.52,
        ..default()
    });
    let trunk_mat = std_mats.add(StandardMaterial {
        base_color: Color::srgb(0.24, 0.16, 0.10),
        perceptual_roughness: 0.94,
        ..default()
    });
    let pine_mat = wet_mats.add(WetMaterial {
        base: StandardMaterial {
            base_color: Color::srgb(0.11, 0.20, 0.10),
            perceptual_roughness: 0.88,
            ..default()
        },
        extension: Wet::surface(),
    });

    // 1. Uneven heightfield outdoor terrain (cut out under garage pit!).
    let terrain_mesh = with_tangents(build_terrain_mesh(&mud));
    let bare = match terrain_mesh.attribute(Mesh::ATTRIBUTE_COLOR) {
        Some(bevy::mesh::VertexAttributeValues::Float32x4(colours)) => colours.clone(),
        _ => unreachable!("the terrain is built with vertex colours"),
    };
    let terrain_col = Collider::trimesh_from_mesh(&terrain_mesh)
        .unwrap_or_else(|| Collider::cuboid(230.0, 0.2, 230.0));
    commands.spawn((
        Name::new("Outdoor_Terrain"),
        SnowCover { bare, shown: 0 },
        Mesh3d(meshes.add(terrain_mesh)),
        MeshMaterial3d(terrain_mat),
        RigidBody::Static,
        terrain_col,
        Transform::IDENTITY,
    ));

    // 2. Concrete apron in front of the garage bay (+Z = 4.9 .. 12.2).
    commands.spawn((
        Name::new("Garage_Apron"),
        Mesh3d(meshes.add(concrete_box(Vec3::new(10.6, 0.16, 7.4), Vec3::new(0.0, -0.075, 8.6)))),
        MeshMaterial3d(apron_mat),
        RigidBody::Static,
        Collider::cuboid(10.6, 0.16, 7.4),
        Transform::from_xyz(0.0, -0.075, 8.6),
    ));

    // 3. Garage floor slab split into 4 segments around the recessed inspection pit (X: ±0.56, Z: -3.95..+2.90).
    let slabs: &[(&str, Vec3, Vec3)] = &[
        ("Garage_Slab_Left", Vec3::new(-2.78, -0.08, -0.15), Vec3::new(4.44, 0.16, 10.1)),
        ("Garage_Slab_Right", Vec3::new(2.78, -0.08, -0.15), Vec3::new(4.44, 0.16, 10.1)),
        ("Garage_Slab_Rear", Vec3::new(0.0, -0.08, -4.575), Vec3::new(1.12, 0.16, 1.25)),
        ("Garage_Slab_Front", Vec3::new(0.0, -0.08, 3.90), Vec3::new(1.12, 0.16, 2.00)),
    ];
    for &(name, pos, size) in slabs {
        commands.spawn((
            Name::new(name),
            Mesh3d(meshes.add(concrete_box(size, pos))),
            MeshMaterial3d(interior_floor_mat.clone()),
            RigidBody::Static,
            Collider::cuboid(size.x, size.y, size.z),
            Transform::from_translation(pos),
        ));
    }

    // 4. Recessed Inspection Pit (оглядова яма) walls, floor & rear concrete stairs!
    let pit_floor_y = -1.58_f32;
    let pit_walls: &[(&str, Vec3, Vec3)] = &[
        ("Pit_Floor", Vec3::new(0.0, pit_floor_y - 0.08, -0.525), Vec3::new(1.36, 0.16, 7.10)),
        ("Pit_Wall_Left", Vec3::new(-0.62, pit_floor_y * 0.5, -0.525), Vec3::new(0.12, 1.60, 7.10)),
        ("Pit_Wall_Right", Vec3::new(0.62, pit_floor_y * 0.5, -0.525), Vec3::new(0.12, 1.60, 7.10)),
        ("Pit_Wall_Front", Vec3::new(0.0, pit_floor_y * 0.5, 2.96), Vec3::new(1.36, 1.60, 0.12)),
        ("Pit_Wall_Rear", Vec3::new(0.0, pit_floor_y * 0.5, -4.01), Vec3::new(1.36, 1.60, 0.12)),
    ];
    for &(name, pos, size) in pit_walls {
        commands.spawn((
            Name::new(name),
            Mesh3d(meshes.add(concrete_box(size, pos))),
            MeshMaterial3d(interior_floor_mat.clone()),
            RigidBody::Static,
            Collider::cuboid(size.x, size.y, size.z),
            Transform::from_translation(pos),
        ));
    }
    // 7 concrete steps descending from Z = -3.95 (Y=0.0) down toward Z = -2.55 (Y=-1.58).
    let steps = 7usize;
    let step_run = 0.20_f32;
    let step_rise = 1.58 / steps as f32;
    for i in 0..steps {
        let top_y = -(i as f32 + 1.0) * step_rise;
        let h = top_y - pit_floor_y;
        if h < 0.02 {
            continue;
        }
        let cz = -3.95 + (i as f32 + 0.5) * step_run;
        commands.spawn((
            Name::new(format!("Pit_Stair_{i}")),
            Mesh3d(meshes.add(concrete_box(Vec3::new(1.10, h, step_run), Vec3::new(0.0, pit_floor_y + h * 0.5, cz)))),
            MeshMaterial3d(interior_floor_mat.clone()),
            RigidBody::Static,
            Collider::cuboid(1.10, h, step_run),
            Transform::from_xyz(0.0, pit_floor_y + h * 0.5, cz),
        ));
    }
    // Safety steel curb strips along pit edges (painted worn amber/black).
    for sx in [-0.57_f32, 0.57_f32] {
        commands.spawn((
            Name::new("Pit_SafetyCurb"),
            Mesh3d(meshes.add(Cuboid::new(0.055, 0.035, 6.85))),
            MeshMaterial3d(pit_curb_mat.clone()),
            RigidBody::Static,
            Collider::cuboid(0.055, 0.035, 6.85),
            Transform::from_xyz(sx, 0.0175, -0.525),
        ));
    }

    spawn_floor_wear(&mut commands, &mut meshes, &mut wet_mats, &mut images);

    // 5. Soviet brick/concrete walls, roof & steel rafters.
    let wall_h = 4.45_f32;
    let wall_t = 0.30_f32;
    let walls: &[(&str, Vec3, Vec3)] = &[
        ("Garage_Wall_Rear", Vec3::new(0.0, wall_h * 0.5, -5.2), Vec3::new(10.3, wall_h, wall_t)),
        ("Garage_Wall_Left", Vec3::new(-5.0, wall_h * 0.5, -0.15), Vec3::new(wall_t, wall_h, 10.4)),
        ("Garage_Wall_Right", Vec3::new(5.0, wall_h * 0.5, -0.15), Vec3::new(wall_t, wall_h, 10.4)),
        // Front wall piers framing the 4.30 m double-gate opening.
        ("Garage_Pier_FrontL", Vec3::new(-3.575, wall_h * 0.5, 4.85), Vec3::new(2.85, wall_h, wall_t)),
        ("Garage_Pier_FrontR", Vec3::new(3.575, wall_h * 0.5, 4.85), Vec3::new(2.85, wall_h, wall_t)),
        ("Garage_Header_Front", Vec3::new(0.0, 3.875, 4.85), Vec3::new(4.30, 1.15, wall_t)),
    ];
    for &(name, pos, size) in walls {
        commands.spawn((
            Name::new(name),
            Mesh3d(meshes.add(with_tangents(Cuboid::from_size(size)))),
            MeshMaterial3d(brick_mat.clone()),
            RigidBody::Static,
            Collider::cuboid(size.x, size.y, size.z),
            Transform::from_translation(pos),
        ));
    }
    commands.spawn((
        Name::new("Garage_Roof"),
        Mesh3d(meshes.add(Cuboid::new(11.2, 0.24, 11.4))),
        MeshMaterial3d(roof_mat),
        RigidBody::Static,
        Collider::cuboid(11.2, 0.24, 11.4),
        Transform::from_xyz(0.0, 4.58, -0.05),
    ));
    for rz in [-3.4_f32, -0.5_f32, 2.3_f32] {
        commands.spawn((
            Name::new("Garage_Rafter"),
            Mesh3d(meshes.add(Cuboid::new(9.7, 0.22, 0.14))),
            MeshMaterial3d(steel_dark_mat.clone()),
            Transform::from_xyz(0.0, 4.32, rz),
        ));
    }

    // 6. Hinged double steel garage gates (start wide open outward so sunlight floods inside).
    let gate_w = 2.13_f32;
    let gate_h = 3.26_f32;
    for (name, hinge_x, sign, open_ang) in [
        ("Garage_Gate_L", -2.14_f32, 1.0_f32, 1.72_f32),
        ("Garage_Gate_R", 2.14_f32, -1.0_f32, -1.72_f32),
    ] {
        let open_rot = Quat::from_rotation_y(open_ang);
        commands
            .spawn((
                Name::new(name),
                GarageGate {
                    closed_rot: Quat::IDENTITY,
                    open_angle: open_ang,
                    progress: 1.0,
                    is_open: true,
                },
                Transform::from_xyz(hinge_x, 0.0, 4.92).with_rotation(open_rot),
                Visibility::Visible,
            ))
            .with_children(|p| {
                p.spawn((
                    Mesh3d(meshes.add(with_tangents(Cuboid::new(gate_w, gate_h, 0.07)))),
                    MeshMaterial3d(gate_mat.clone()),
                    // No body of its own: a collider alone follows the gate. With one, physics
                    // wrote its pose back into the swinging parent and left it skewed.
                    Collider::cuboid(gate_w, gate_h, 0.07),
                    Transform::from_xyz(sign * gate_w * 0.5, gate_h * 0.5 + 0.02, 0.0),
                ));
                // Steel gate crossbar brace.
                p.spawn((
                    Mesh3d(meshes.add(Cuboid::new(gate_w * 0.92, 0.09, 0.10))),
                    MeshMaterial3d(steel_dark_mat.clone()),
                    Transform::from_xyz(sign * gate_w * 0.5, 1.55, 0.02),
                ));
            });
    }

    // 7. Wall light switch beside left doorway pier (interactive toggle via E).
    commands.spawn((
        Name::new("Garage_LightSwitch"),
        GarageLightSwitch,
        Mesh3d(meshes.add(Cuboid::new(0.11, 0.16, 0.04))),
        MeshMaterial3d(switch_mat),
        RigidBody::Static,
        Collider::cuboid(0.18, 0.24, 0.14),
        Transform::from_xyz(-2.48, 1.32, 4.68),
    ));

    // 8. High-detail 3D workshop lamps (pendants, wall T8 tubes, pit bulkheads & twin tripod halogens)
    //    with realistic Bevy 0.20 physical lumen outputs so light clearly hits & reflects off the Bukhanka!
    let _ = &std_mats;
    let pendant_scene: Handle<WorldAsset> = asset_server.load("models/lamp_enamel_pendant.glb#Scene0");
    let t8_scene: Handle<WorldAsset> = asset_server.load("models/lamp_fluorescent_t8.glb#Scene0");
    let pit_scene: Handle<WorldAsset> = asset_server.load("models/lamp_pit_bulkhead.glb#Scene0");
    let tripod_scene: Handle<WorldAsset> = asset_server.load("models/lamp_tripod_halogen.glb#Scene0");

    // 8a. 3 Soviet green-enamel ceiling pendant lamps (canopy flush under roof at Y = 4.46 m).
    for (idx, (lx, lz, spot_lm, bounce_lm, cast_shadow)) in [
        (0.0_f32, -1.35_f32, 420_000.0_f32, 95_000.0_f32, true),
        (0.0_f32,  1.85_f32, 420_000.0_f32, 95_000.0_f32, false),
        (-3.0_f32, -4.35_f32, 280_000.0_f32, 65_000.0_f32, false),
    ]
    .iter()
    .enumerate()
    {
        commands.spawn((
            Name::new(format!("Garage_PendantLamp_{idx}")),
            WorkshopLampModel { is_tube: false, is_halogen: false },
            WorldAssetRoot(pendant_scene.clone()),
            Transform::from_xyz(*lx, 4.46, *lz),
        ));
        commands.spawn((
            Name::new(format!("Garage_WorkLight_{idx}")),
            ShopLampLight { base_intensity: *spot_lm },
            SpotLight {
                color: Color::srgb(1.0, 0.86, 0.64),
                intensity: *spot_lm,
                range: 20.0,
                radius: 0.22,
                inner_angle: 0.58,
                outer_angle: 1.28,
                shadow_maps_enabled: *cast_shadow,
                shadow_depth_bias: 0.03,
                shadow_normal_bias: 1.4,
                ..default()
            },
            VolumetricLight,
            Transform::from_xyz(*lx, 3.84, *lz).looking_at(Vec3::new(*lx, 0.4, *lz), Vec3::X),
        ));
        // Soft warm ceiling bounce so rafters & upper Bukhanka curves catch natural shop light.
        commands.spawn((
            Name::new(format!("Garage_BounceLight_{idx}")),
            ShopLampLight { base_intensity: *bounce_lm },
            PointLight {
                color: Color::srgb(1.0, 0.88, 0.68),
                intensity: *bounce_lm,
                range: 10.5,
                radius: 0.25,
                shadow_maps_enabled: false,
                ..default()
            },
            Transform::from_xyz(*lx, 3.55, *lz),
        ));
    }

    // 8b. 4 side-wall twin-tube T8 fluorescent shop fixtures illuminating Bukhanka sides, arches & tires!
    for (idx, (wx, wz, yaw, nx)) in [
        (-4.84_f32, -1.75_f32, -std::f32::consts::FRAC_PI_2,  1.0_f32),
        (-4.84_f32,  1.75_f32, -std::f32::consts::FRAC_PI_2,  1.0_f32),
        ( 4.84_f32, -1.75_f32,  std::f32::consts::FRAC_PI_2, -1.0_f32),
        ( 4.84_f32,  1.75_f32,  std::f32::consts::FRAC_PI_2, -1.0_f32),
    ]
    .iter()
    .enumerate()
    {
        commands.spawn((
            Name::new(format!("Garage_WallT8_{idx}")),
            WorkshopLampModel { is_tube: true, is_halogen: false },
            WorldAssetRoot(t8_scene.clone()),
            Transform::from_xyz(*wx, 2.38, *wz).with_rotation(Quat::from_rotation_y(*yaw)),
        ));
        commands.spawn((
            Name::new(format!("Garage_WallT8Light_{idx}")),
            ShopLampLight { base_intensity: 240_000.0 },
            PointLight {
                color: Color::srgb(0.86, 0.94, 1.0),
                intensity: 240_000.0,
                range: 14.0,
                radius: 0.36,
                shadow_maps_enabled: false,
                ..default()
            },
            Transform::from_xyz(*wx + nx * 0.28, 2.34, *wz),
        ));
    }

    // 8c. 4 recessed Soviet oval bulkhead cage lamps inside the inspection pit illuminating the underbody!
    for (idx, (px, pz, yaw, nx)) in [
        (-0.55_f32, -1.35_f32, -std::f32::consts::FRAC_PI_2,  1.0_f32),
        ( 0.55_f32, -1.35_f32,  std::f32::consts::FRAC_PI_2, -1.0_f32),
        (-0.55_f32,  1.15_f32, -std::f32::consts::FRAC_PI_2,  1.0_f32),
        ( 0.55_f32,  1.15_f32,  std::f32::consts::FRAC_PI_2, -1.0_f32),
    ]
    .iter()
    .enumerate()
    {
        commands.spawn((
            Name::new(format!("Pit_BulkheadLamp_{idx}")),
            WorkshopLampModel { is_tube: false, is_halogen: false },
            WorldAssetRoot(pit_scene.clone()),
            Transform::from_xyz(*px, -0.82, *pz).with_rotation(Quat::from_rotation_y(*yaw)),
        ));
        commands.spawn((
            Name::new(format!("Pit_BulkheadLight_{idx}")),
            ShopLampLight { base_intensity: 175_000.0 },
            PointLight {
                color: Color::srgb(1.0, 0.82, 0.52),
                intensity: 175_000.0,
                range: 9.0,
                radius: 0.14,
                shadow_maps_enabled: false,
                ..default()
            },
            Transform::from_xyz(*px + nx * 0.24, -0.68, *pz),
        ));
    }

    // 8d. 2 standing twin-head yellow halogen tripod work floodlights aimed directly at the Bukhanka body & arches!
    for (idx, (tx, tz, aim_target, cast_shadow)) in [
        (-4.05_f32,  1.95_f32, Vec3::new(-0.2, 1.05, 0.85), true),
        ( 2.85_f32, -1.55_f32, Vec3::new(0.3, 1.05, -0.35), false),
    ]
    .iter()
    .enumerate()
    {
        let dir = Vec3::new(aim_target.x - *tx, 0.0, aim_target.z - *tz).normalize_or(Vec3::Z);
        let yaw = dir.x.atan2(dir.z); // lamp front faces local +Z after export_yup!
        let spot_origin = Vec3::new(*tx + dir.x * 0.14, 1.56, *tz + dir.z * 0.14);
        commands.spawn((
            Name::new(format!("Garage_TripodHalogen_{idx}")),
            WorkshopLampModel { is_tube: false, is_halogen: true },
            WorldAssetRoot(tripod_scene.clone()),
            RigidBody::Static,
            Collider::cylinder(0.42, 1.52),
            Transform::from_xyz(*tx, 0.0, *tz).with_rotation(Quat::from_rotation_y(yaw)),
        ));
        commands.spawn((
            Name::new(format!("Garage_TripodSpot_{idx}")),
            ShopLampLight { base_intensity: 540_000.0 },
            SpotLight {
                color: Color::srgb(1.0, 0.92, 0.72),
                intensity: 540_000.0,
                range: 18.0,
                radius: 0.18,
                inner_angle: 0.48,
                outer_angle: 1.08,
                shadow_maps_enabled: *cast_shadow,
                shadow_depth_bias: 0.025,
                shadow_normal_bias: 1.2,
                ..default()
            },
            VolumetricLight,
            Transform::from_translation(spot_origin).looking_at(*aim_target, Vec3::Y),
        ));
    }

    // 9. Wooden workbench along rear-left wall (top surface Y = 0.90 m) + steel legs + pegboard.
    commands.spawn((
        Name::new("Garage_WorkbenchTop"),
        Mesh3d(meshes.add(with_tangents(Cuboid::new(3.2, 0.08, 0.88)))),
        MeshMaterial3d(wood_mat.clone()),
        RigidBody::Static,
        Collider::cuboid(3.2, 0.08, 0.88),
        Transform::from_xyz(-3.0, 0.86, -4.52),
    ));
    for lx in [-4.48_f32, -1.52_f32] {
        commands.spawn((
            Name::new("Garage_WorkbenchLeg"),
            Mesh3d(meshes.add(Cuboid::new(0.08, 0.82, 0.78))),
            MeshMaterial3d(steel_dark_mat.clone()),
            RigidBody::Static,
            Collider::cuboid(0.08, 0.82, 0.78),
            Transform::from_xyz(lx, 0.41, -4.52),
        ));
    }
    commands.spawn((
        Name::new("Garage_WorkbenchShelf"),
        Mesh3d(meshes.add(with_tangents(Cuboid::new(3.0, 0.04, 0.74)))),
        MeshMaterial3d(wood_mat.clone()),
        RigidBody::Static,
        Collider::cuboid(3.0, 0.04, 0.74),
        Transform::from_xyz(-3.0, 0.24, -4.52),
    ));

    // 10. Steel parts shelves on right wall.
    for sy in SHELF_HEIGHTS {
        commands.spawn((
            Name::new("Garage_PartsShelf"),
            Mesh3d(meshes.add(Cuboid::from_size(SHELF_SIZE))),
            MeshMaterial3d(steel_dark_mat.clone()),
            RigidBody::Static,
            Collider::cuboid(SHELF_SIZE.x, SHELF_SIZE.y, SHELF_SIZE.z),
            Transform::from_xyz(SHELF_CENTRE_XZ.x, sy, SHELF_CENTRE_XZ.y),
        ));
    }
    for sz in SHELF_POST_Z {
        for sx in SHELF_POST_X {
            commands.spawn((
                Name::new("Garage_ShelfPost"),
                Mesh3d(meshes.add(Cuboid::from_size(SHELF_POST_SIZE))),
                MeshMaterial3d(steel_dark_mat.clone()),
                Transform::from_xyz(sx, SHELF_POST_SIZE.y * 0.5, sz),
            ));
        }
    }

    // 11. Oil drums & hangable WorkLamp hooks (in pit, beside engine, above workbench).
    commands.spawn((
        Name::new("Garage_OilDrum_1"),
        Mesh3d(meshes.add(Cylinder::new(0.29, 0.88))),
        MeshMaterial3d(drum_red_mat.clone()),
        RigidBody::Static,
        Collider::cylinder(0.29, 0.88),
        Transform::from_xyz(4.25, 0.44, -3.55),
    ));
    // The other stands open for what is drained out of the van: a shell seen from both sides
    // and a black bottom.
    let waste_mat = std_mats.add(StandardMaterial {
        base_color: Color::srgb(0.16, 0.17, 0.18),
        perceptual_roughness: 0.55,
        metallic: 0.6,
        double_sided: true,
        cull_mode: None,
        ..default()
    });
    let dregs_mat = std_mats.add(StandardMaterial {
        base_color: Color::srgb(0.02, 0.015, 0.01),
        perceptual_roughness: 0.15,
        ..default()
    });
    commands.spawn((
        Name::new("Garage_WasteDrum"),
        Mesh3d(meshes.add(Cylinder::new(0.29, 0.88).mesh().without_caps())),
        MeshMaterial3d(waste_mat),
        RigidBody::Static,
        Collider::cylinder(0.29, 0.88),
        Transform::from_translation(WASTE_DRUM),
        FluidServicePoint { kind: ServicePointKind::WasteDrum },
        FluidContainer { kind: FluidKind::MotorOil, liters: 0.0, max_liters: 200.0 },
        children![(
            Mesh3d(meshes.add(Circle::new(0.288))),
            MeshMaterial3d(dregs_mat),
            Transform::from_xyz(0.0, -0.40, 0.0).with_rotation(Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2)),
        )],
    ));
    for (node, label, pos) in [
        ("Pit Hook (Underbody)", LocKey::PartHookPit, Vec3::new(-0.46, -0.52, -0.15)),
        ("Workbench Lamp Hook", LocKey::PartHookWorkbench, Vec3::new(-1.55, 1.85, -4.52)),
        ("Front Bay Lamp Hook", LocKey::PartHookFrontBay, Vec3::new(1.35, 1.95, 1.25)),
    ] {
        commands.spawn((
            Name::new(node),
            WorkLampHook {
                label,
                occupied: None,
            },
            Mesh3d(meshes.add(Torus::new(0.012, 0.04))),
            MeshMaterial3d(pit_curb_mat.clone()),
            RigidBody::Static,
            Sensor,
            lamp_hook_collider(),
            Transform::from_translation(pos).with_rotation(Quat::from_rotation_x(std::f32::consts::FRAC_PI_2)),
        ));
    }

    // 12. Wooden perimeter fence & Soviet pine trees around the yard & off-road track.
    let post_mesh = meshes.add(with_tangents(Cuboid::new(0.16, 1.4, 0.16)));
    let rail_mesh = meshes.add(with_tangents(Cuboid::new(0.08, 0.10, 4.0)));
    for side in [-1.0_f32, 1.0_f32] {
        let fx = side * 22.0;
        for step in -2..=6 {
            let fz = step as f32 * 4.0;
            let fy = terrain_height_at(fx, fz);
            commands.spawn((
                Mesh3d(post_mesh.clone()),
                MeshMaterial3d(wood_mat.clone()),
                Transform::from_xyz(fx, fy + 0.70, fz),
            ));
            if step < 6 {
                let ny = terrain_height_at(fx, fz + 2.0);
                commands.spawn((
                    Mesh3d(rail_mesh.clone()),
                    MeshMaterial3d(wood_mat.clone()),
                    Transform::from_xyz(fx, ny + 1.05, fz + 2.0),
                ));
                commands.spawn((
                    Mesh3d(rail_mesh.clone()),
                    MeshMaterial3d(wood_mat.clone()),
                    Transform::from_xyz(fx, ny + 0.55, fz + 2.0),
                ));
            }
        }
    }

    let trunk_mesh = meshes.add(Cylinder::new(0.24, 5.2));
    let cone1 = meshes.add(Cone::new(2.1, 3.6));
    let cone2 = meshes.add(Cone::new(1.6, 3.2));
    let cone3 = meshes.add(Cone::new(1.05, 2.5));
    let pine_spots: &[(f32, f32, f32)] = &[
        (-13.5, 8.0, 1.05),
        (-16.0, 18.0, 1.18),
        (-11.0, 29.0, 0.96),
        (-22.0, 42.0, 1.25),
        (13.0, 9.5, 0.92),
        (16.5, 21.0, 1.12),
        (18.0, 35.0, 1.30),
        (14.0, 52.0, 1.08),
        (-9.0, -14.0, 1.15),
        (2.0, -18.5, 1.22),
        (14.0, -13.0, 0.98),
        (-18.5, -6.0, 1.04),
        (23.5, 5.0, 1.20),
        (-6.0, 62.0, 1.35),
        (9.5, 68.0, 1.18),
        (26.0, 26.0, 1.10),
        (-27.0, 25.0, 1.24),
        (28.0, 48.0, 1.14),
    ];
    for &(px, pz, sc) in pine_spots {
        let py = terrain_height_at(px, pz);
        commands
            .spawn((
                Name::new("Yard_PineTree"),
                Transform::from_xyz(px, py, pz).with_scale(Vec3::splat(sc)),
                Visibility::Visible,
            ))
            .with_children(|t| {
                t.spawn((
                    Mesh3d(trunk_mesh.clone()),
                    MeshMaterial3d(trunk_mat.clone()),
                    RigidBody::Static,
                    Collider::cylinder(0.24, 5.2),
                    Transform::from_xyz(0.0, 2.6, 0.0),
                ));
                t.spawn((
                    Mesh3d(cone1.clone()),
                    MeshMaterial3d(pine_mat.clone()),
                    Transform::from_xyz(0.0, 3.8, 0.0),
                ));
                t.spawn((
                    Mesh3d(cone2.clone()),
                    MeshMaterial3d(pine_mat.clone()),
                    Transform::from_xyz(0.0, 5.5, 0.0),
                ));
                t.spawn((
                    Mesh3d(cone3.clone()),
                    MeshMaterial3d(pine_mat.clone()),
                    Transform::from_xyz(0.0, 7.0, 0.0),
                ));
            });
    }
}

fn animate_garage_gates(
    time: Res<Time>,
    mut gates: Query<(&mut GarageGate, &mut Transform)>,
) {
    let dt = time.delta_secs();
    for (mut g, mut tf) in &mut gates {
        let target = if g.is_open { 1.0 } else { 0.0 };
        if (g.progress - target).abs() > 0.002 {
            g.progress = (g.progress + (target - g.progress) * (dt * 3.8).min(1.0)).clamp(0.0, 1.0);
            tf.rotation = g.closed_rot * Quat::from_rotation_y(g.open_angle * g.progress);
        }
    }
}

fn on_workshop_lamp_ready(
    ready: On<WorldInstanceReady>,
    mut commands: Commands,
    lamps: Query<&WorkshopLampModel>,
    children_q: Query<&Children>,
    mesh_q: Query<(&Mesh3d, Option<&MeshMaterial3d<StandardMaterial>>)>,
    mats: Res<Assets<StandardMaterial>>,
) {
    let Ok(lamp) = lamps.get(ready.entity) else {
        return;
    };
    let mut stack = vec![ready.entity];
    while let Some(ent) = stack.pop() {
        if let Ok((_m, mat_opt)) = mesh_q.get(ent) {
            // Prevent lamp shade/cage/bezel/glass from shadowing its own light emitter!
            commands.entity(ent).insert(NotShadowCaster);
            if let Some(mh) = mat_opt
                && let Some(mat) = mats.get(&mh.0)
                && (mat.emissive.red + mat.emissive.green + mat.emissive.blue) > 0.2
            {
                let base_emissive = if lamp.is_halogen {
                    LinearRgba::new(16.0, 12.5, 6.2, 1.0)
                } else if lamp.is_tube {
                    LinearRgba::new(7.5, 9.8, 12.0, 1.0)
                } else {
                    LinearRgba::new(12.0, 8.8, 4.6, 1.0)
                };
                commands
                    .entity(ent)
                    .insert((ShopLampBulb, LampEmissiveSurface { base_emissive }));
            }
        }
        if let Ok(ch) = children_q.get(ent) {
            stack.extend(ch.iter());
        }
    }
}

fn sync_shop_lights(
    state: Res<GarageLightsState>,
    mut spots: Query<(&ShopLampLight, &mut SpotLight), Without<PointLight>>,
    mut points: Query<(&ShopLampLight, &mut PointLight), Without<SpotLight>>,
    bulbs: Query<(&MeshMaterial3d<StandardMaterial>, &LampEmissiveSurface), With<ShopLampBulb>>,
    mut mats: ResMut<Assets<StandardMaterial>>,
) {
    if !state.is_changed() {
        return;
    }
    for (cfg, mut spot) in &mut spots {
        spot.intensity = if state.on { cfg.base_intensity } else { 0.0 };
    }
    for (cfg, mut pt) in &mut points {
        pt.intensity = if state.on { cfg.base_intensity } else { 0.0 };
    }
    for (h, em) in &bulbs {
        if let Some(mut mat) = mats.get_mut(&h.0) {
            mat.emissive = if state.on {
                em.base_emissive
            } else {
                LinearRgba::BLACK
            };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The garage and yard as the game builds them, without a window or a renderer.
    fn built_yard() -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Mesh>()
            .init_asset::<Image>()
            .init_asset::<StandardMaterial>()
            .init_asset::<WetMaterial>()
            .init_asset::<WorldAsset>()
            .insert_resource(MudPatchZones::default())
            .add_systems(Startup, setup_garage_and_yard);
        app.update();
        app
    }

    #[test]
    fn a_gate_swung_shut_has_its_panel_square_in_it_and_solid() {
        use bevy::ecs::system::RunSystemOnce;
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, TransformPlugin, AssetPlugin::default(), PhysicsPlugins::default()))
            .init_asset::<Mesh>()
            .init_asset::<Image>()
            .init_asset::<StandardMaterial>()
            .init_asset::<WetMaterial>()
            .init_asset::<WorldAsset>()
            .insert_resource(MudPatchZones::default())
            // Several frames to a physics tick, as on a fast screen.
            .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(std::time::Duration::from_secs_f64(1.0 / 240.0)))
            .add_systems(Startup, setup_garage_and_yard)
            .add_systems(Update, animate_garage_gates);
        app.finish();
        app.cleanup();
        app.update();
        // Out through the left gate's doorway, from inside.
        let ahead = |app: &mut App| {
            app.world_mut()
                .run_system_once(|space: SpatialQuery| {
                    let from = Vec3::new(-1.0, 2.2, 4.0);
                    space.cast_ray(from, Dir3::Z, 3.0, true, &SpatialQueryFilter::default()).map(|hit| hit.distance)
                })
                .unwrap()
        };
        for open in [false, true, false] {
            let world = app.world_mut();
            for mut gate in world.query::<&mut GarageGate>().iter_mut(world) {
                gate.is_open = open;
            }
            for _ in 0..240 * 4 {
                app.update();
            }
            let world = app.world_mut();
            let mut panels = world.query::<(&ChildOf, &Transform, &Collider)>();
            let gates: Vec<_> = panels
                .iter(world)
                .filter(|(of, ..)| world.get::<GarageGate>(of.parent()).is_some())
                .map(|(_, at, _)| *at)
                .collect();
            assert_eq!(gates.len(), 2);
            for at in gates {
                assert!(at.rotation.angle_between(Quat::IDENTITY) < 1e-3, "open {open}: {at:?}");
                assert!((at.translation.x.abs() - 1.065).abs() < 1e-3 && at.translation.z.abs() < 1e-3, "open {open}: {at:?}");
            }
            let hit = ahead(&mut app);
            assert_eq!(hit.is_some_and(|d| (d - 0.885).abs() < 0.01), !open, "open {open}: {hit:?}");
        }
    }

    #[test]
    fn ground_and_wall_tiles_are_1024_px_with_mips_and_anisotropy() {
        let app = built_yard();
        let images = app.world().resource::<Assets<Image>>();
        let large: Vec<&Image> = images.iter().map(|(_, i)| i).filter(|i| i.width() == 1024).collect();
        assert_eq!(large.len(), 9, "albedo, normal and roughness for concrete, dirt and brick");
        let chain_bytes: usize = (0..11).map(|level| (1024usize >> level).pow(2) * 4).sum();
        for image in large {
            assert_eq!(image.texture_descriptor.mip_level_count, 11);
            assert_eq!(image.data.as_ref().unwrap().len(), chain_bytes);
            let ImageSampler::Descriptor(sampler) = &image.sampler else { panic!("default sampler") };
            assert_eq!(sampler.anisotropy_clamp, 8);
        }
    }

    #[test]
    fn mips_average_light_and_keep_normals_unit_length() {
        let lut: [f32; 256] = std::array::from_fn(|i| {
            let c = i as f32 / 255.0;
            if c <= 0.040_45 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
        });
        let checker = [[0, 0, 0, 255], [255, 255, 255, 255], [255, 255, 255, 255], [0, 0, 0, 255]].concat();
        // Half black, half white is half the light, which is 188 in sRGB and not 128.
        assert_eq!(half_level(2, &checker, MapKind::Colour, &lut)[..3], [188, 188, 188]);
        let tilted = [[218, 128, 218, 255], [38, 128, 218, 255]].concat().repeat(2);
        let n = half_level(2, &tilted, MapKind::Normal, &lut);
        assert_eq!(n[..3], [128, 128, 255]);
    }

    #[test]
    fn every_work_lamp_hook_has_a_ring_to_be_seen_by() {
        let mut app = built_yard();
        let world = app.world_mut();
        let mut hooks = world.query_filtered::<(Has<Mesh3d>, Has<MeshMaterial3d<StandardMaterial>>), With<WorkLampHook>>();
        let seen: Vec<_> = hooks.iter(world).collect();
        assert_eq!(seen, [(true, true); 3]);
    }

    #[test]
    fn floor_wear_lies_on_concrete_and_never_over_the_pit() {
        let mut app = built_yard();
        let world = app.world_mut();
        let mut wear = world.query::<(&Name, &Mesh3d, &Transform, &MeshMaterial3d<WetMaterial>)>();
        let (meshes, materials) = (world.resource::<Assets<Mesh>>(), world.resource::<Assets<WetMaterial>>());
        let mut found = 0;
        let mut oil = false;
        for (name, mesh, transform, material) in wear.iter(world) {
            if name.as_str() != "Garage_FloorWear" {
                continue;
            }
            found += 1;
            let material = &materials.get(&material.0).unwrap().base;
            assert_eq!(material.alpha_mode, AlphaMode::Blend);
            oil |= material.perceptual_roughness == OIL_ROUGHNESS;
            assert!(transform.translation.y > 0.0 && transform.translation.y < 0.02);
            let mesh = meshes.get(&mesh.0).unwrap();
            let positions = mesh.attribute(Mesh::ATTRIBUTE_POSITION).unwrap().as_float3().unwrap();
            for p in positions {
                let over_pit = p[0].abs() < 0.56 && p[2] > -3.95 && p[2] < 2.9;
                assert!(!over_pit, "wear hangs over the pit at {p:?}");
            }
            // Wound to face up.
            let indices: Vec<usize> = mesh.indices().unwrap().iter().collect();
            for tri in indices.chunks(3) {
                let [a, b, c] = [0, 1, 2].map(|i| Vec3::from(positions[tri[i]]));
                assert!((b - a).cross(c - a).y >= 0.0);
            }
        }
        assert_eq!(found, 13);
        assert!(oil, "no oil stain");
    }

    #[test]
    fn snow_whitens_the_yard_and_thaws_off_it_again() {
        let mut app = built_yard();
        app.init_resource::<SurfaceState>().add_systems(Update, lay_snow_on_terrain);
        let colours = |app: &mut App| -> Vec<[f32; 4]> {
            let world = app.world_mut();
            let handle = world.query_filtered::<&Mesh3d, With<SnowCover>>().single(world).unwrap().0.clone();
            match world.resource::<Assets<Mesh>>().get(&handle).unwrap().attribute(Mesh::ATTRIBUTE_COLOR) {
                Some(bevy::mesh::VertexAttributeValues::Float32x4(c)) => c.clone(),
                _ => panic!("no colours"),
            }
        };
        let bare = colours(&mut app);
        app.world_mut().resource_mut::<SurfaceState>().snow_depth = 0.2;
        app.update();
        assert!(colours(&mut app).iter().all(|c| c[2] > 1.4));
        app.world_mut().resource_mut::<SurfaceState>().snow_depth = 0.0;
        app.update();
        assert_eq!(colours(&mut app), bare);

        let mud = [0.24, 0.19, 0.14, 1.0];
        assert_eq!(snowed(mud, 0.5, 0.05), mud, "thin snow leaves the mud showing");
        assert!(snowed(mud, 0.5, 0.12)[0] > 1.0);
    }

    #[test]
    fn every_normal_mapped_mesh_has_tangents() {
        let mut app = built_yard();
        let world = app.world_mut();
        let mut plain = world.query::<(&Mesh3d, &MeshMaterial3d<StandardMaterial>)>();
        let mut wet = world.query::<(&Mesh3d, &MeshMaterial3d<WetMaterial>)>();
        let meshes = world.resource::<Assets<Mesh>>();
        let mapped = plain
            .iter(world)
            .filter(|(_, m)| world.resource::<Assets<StandardMaterial>>().get(&m.0).unwrap().normal_map_texture.is_some())
            .map(|(mesh, _)| mesh)
            .chain(
                wet.iter(world)
                    .filter(|(_, m)| world.resource::<Assets<WetMaterial>>().get(&m.0).unwrap().base.normal_map_texture.is_some())
                    .map(|(mesh, _)| mesh),
            );
        let mut checked = 0;
        for mesh in mapped {
            assert!(meshes.get(&mesh.0).unwrap().contains_attribute(Mesh::ATTRIBUTE_TANGENT));
            checked += 1;
        }
        assert!(checked > 30, "only {checked} normal-mapped meshes found");
    }
}
