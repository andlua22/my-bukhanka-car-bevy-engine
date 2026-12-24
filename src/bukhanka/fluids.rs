use avian3d::prelude::*;
use bevy::asset::RenderAssetUsages;
use bevy::image::Image;
use std::collections::HashMap;

use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

use super::engine_heat::BLOWN_GASKET_LPS;
use super::gearbox_sim::PartCondition;
use super::i18n::LocKey;
use super::assets::{HingePart, BoltSocket, BukhankaRegistry, DetachablePart};
use super::environment::terrain_height_at;

/// Unified real-time liquid types for the UAZ-452 simulator.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum FluidKind {
    MotorOil,
    Coolant,
    Gasoline,
}

impl FluidKind {
    pub fn key(self) -> LocKey {
        match self {
            Self::MotorOil => LocKey::FluidMotorOil,
            Self::Coolant => LocKey::FluidCoolant,
            Self::Gasoline => LocKey::FluidGasoline,
        }
    }

    pub fn color(self) -> Color {
        match self {
            Self::MotorOil => Color::srgba(0.06, 0.045, 0.022, 0.96),
            Self::Coolant => Color::srgba(0.06, 0.56, 0.62, 0.84),
            Self::Gasoline => Color::srgba(0.70, 0.66, 0.30, 0.55),
        }
    }

    pub fn density_kg_per_l(self) -> f32 {
        match self {
            Self::MotorOil => 0.88,
            Self::Coolant => 1.06,
            Self::Gasoline => 0.75,
        }
    }
}

/// Attached to physical canisters (`Item_Jerrycan_20L`, `Item_Canister_MotorOil_5L`,
/// `Item_Canister_Coolant_5L`) and `Tool_OilDrainPan`.
#[derive(Component, Debug, Clone)]
pub struct FluidContainer {
    pub kind: FluidKind,
    pub liters: f32,
    pub max_liters: f32,
}

/// `Part_FluidLevel_*` child of the drain pan or a jug: a flat surface whose node origin is on the
/// inner floor and whose vertices are at the full level.
#[derive(Component, Debug)]
pub struct FluidLevelSurface;

/// Sinks each fluid surface to the share of its container that is filled, and hides it when empty.
pub(crate) fn update_fluid_levels(
    containers: Query<&FluidContainer>,
    mut levels: Query<(&ChildOf, &mut Transform, &mut Visibility), With<FluidLevelSurface>>,
) {
    for (parent, mut tf, mut vis) in &mut levels {
        let Ok(c) = containers.get(parent.parent()) else {
            continue;
        };
        let fill = (c.liters / c.max_liters).clamp(0.0, 1.0);
        // `Inherited`, so that it goes out of sight with a packed container.
        let want = if c.liters > 0.001 { Visibility::Inherited } else { Visibility::Hidden };
        if *vis != want {
            *vis = want;
        }
        if tf.scale.y != fill {
            tf.scale.y = fill;
        }
    }
}

/// The dipstick's rod in the part's own frame, from the tip up to the stopper, as it is modelled.
const DIPSTICK_ROD: [Vec2; 6] = [
    Vec2::new(0.1845, -0.318),
    Vec2::new(0.145, -0.311),
    Vec2::new(0.095, -0.298),
    Vec2::new(0.0485, -0.234),
    Vec2::new(0.0125, -0.066),
    Vec2::new(0.004, -0.017),
];
/// The marks, measured up the rod from its tip: 3.5 litres and full.
pub const DIPSTICK_MIN_M: f32 = 0.04;
pub const DIPSTICK_MAX_M: f32 = 0.08;

/// How far up from its tip the stick comes out wet with this much oil in the sump.
pub fn dipstick_wet_m(oil_l: f32) -> f32 {
    ((oil_l - 1.5) / 4.0 * DIPSTICK_MAX_M).max(0.0)
}

/// What the wet end says against the marks.
pub fn dipstick_reading(oil_l: f32) -> LocKey {
    let wet = dipstick_wet_m(oil_l);
    if wet <= 0.0 {
        LocKey::FluidDipstickDry
    } else if wet < DIPSTICK_MIN_M {
        LocKey::FluidDipstickLow
    } else if wet <= DIPSTICK_MAX_M + 1e-4 {
        LocKey::FluidDipstickOk
    } else {
        LocKey::FluidDipstickHigh
    }
}

/// The oil and the marks on a dipstick that is out of its tube.
#[derive(Component)]
pub struct DipstickFilm;

/// Each straight run of the rod from its tip up to `length`, as `(from, to)`.
fn rod_runs(length: f32) -> impl Iterator<Item = (Vec3, Vec3)> {
    let mut left = length;
    DIPSTICK_ROD.windows(2).map_while(move |w| {
        let (from, to) = (w[0].extend(0.0), w[1].extend(0.0));
        let run = from.distance(to).min(left);
        left -= run;
        (run > 1e-4).then(|| (from, from + (to - from).normalize() * run))
    })
}

/// A stick drawn out shows the oil as it stood then; put back, it is wiped.
fn wet_the_dipstick(
    mut commands: Commands,
    fluids: Res<VehicleFluids>,
    registry: Res<BukhankaRegistry>,
    parts_q: Query<&DetachablePart>,
    films: Query<(Entity, &ChildOf), With<DipstickFilm>>,
    assets: Res<FluidAssets>,
) {
    let Some(&stick) = registry.parts_by_name.get("Part_UMZ417_Dipstick") else {
        return;
    };
    let out = parts_q.get(stick).is_ok_and(|p| !p.installed);
    let mut wiped = films.iter().filter(|(_, of)| of.parent() == stick).peekable();
    if !out {
        for (film, _) in wiped {
            commands.entity(film).despawn();
        }
        return;
    }
    if wiped.peek().is_some() {
        return;
    }
    let mut piece = |from: Vec3, to: Vec3, radius: f32, mat: &Handle<StandardMaterial>| {
        commands.spawn((
            DipstickFilm,
            ChildOf(stick),
            Mesh3d(assets.rod_mesh.clone()),
            MeshMaterial3d(mat.clone()),
            Transform::from_translation((from + to) * 0.5)
                .with_rotation(Quat::from_rotation_arc(Vec3::Y, (to - from).normalize()))
                .with_scale(Vec3::new(radius, from.distance(to), radius)),
        ));
    };
    for (from, to) in rod_runs(dipstick_wet_m(fluids.oil_liters)) {
        piece(from, to, 0.0045, &assets.film_mat);
    }
    for mark in [DIPSTICK_MIN_M, DIPSTICK_MAX_M] {
        if let Some((from, to)) = rod_runs(mark).last() {
            let along = (to - from).normalize();
            piece(to - along * 0.0015, to + along * 0.0015, 0.0065, &assets.mark_mat);
        }
    }
}

/// Interactive service points attached to the Bukhanka (dipstick, radiator cap,
/// left/right fuel tank fillers).
#[derive(Component, Debug, Clone, Copy)]
pub struct FluidServicePoint {
    pub kind: ServicePointKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum ServicePointKind {
    OilFiller,
    OilDipstick,
    RadiatorCap,
    FuelFillerLeft,
    FuelFillerRight,
    WasteDrum,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum FuelTankSelect {
    #[default]
    Left,
    Right,
    Off,
}

impl FuelTankSelect {
    pub fn key(self) -> LocKey {
        match self {
            Self::Left => LocKey::FluidTankLeft,
            Self::Right => LocKey::FluidTankRight,
            Self::Off => LocKey::FluidTankOff,
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::Left => Self::Right,
            Self::Right => Self::Off,
            Self::Off => Self::Left,
        }
    }
}

/// The most oil the engine holds, poured to the brim of the filler.
pub const OIL_BRIM_L: f32 = 6.5;

/// Live vehicle fluids simulation resource.
#[derive(Resource, Debug, Clone)]
pub struct VehicleFluids {
    pub oil_liters: f32,
    pub oil_max_liters: f32,
    pub oil_leak_rate_lps: f32,

    pub coolant_liters: f32,
    pub coolant_max_liters: f32,
    pub coolant_leak_rate_lps: f32,

    pub fuel_left_liters: f32,
    pub fuel_right_liters: f32,
    pub fuel_tank_max: f32,
    pub fuel_valve: FuelTankSelect,
    pub fuel_leak_rate_lps: f32,

    /// Litres that have left a leak and are not yet in a falling drop: oil, coolant, then the left
    /// and the right tank's fuel.
    pub dripping: [f32; 4],
    /// Coolant that has boiled away as steam.
    pub boiled_off_l: f32,

    /// The filler the funnel stands in, and the funnel itself.
    pub funnel_at: Option<(ServicePointKind, Entity)>,

    pub pouring_active: bool,
    pub active_pour_kind: Option<FluidKind>,
    pub drip_sound_accum: f32,
    pub spawned_service_nodes: bool,
}

impl Default for VehicleFluids {
    fn default() -> Self {
        Self {
            oil_liters: 4.8,
            oil_max_liters: 5.5,
            oil_leak_rate_lps: 0.0,

            coolant_liters: 10.6,
            coolant_max_liters: 12.0,
            coolant_leak_rate_lps: 0.0,

            fuel_left_liters: 34.0,
            fuel_right_liters: 16.0,
            fuel_tank_max: 50.0,
            fuel_valve: FuelTankSelect::Left,
            fuel_leak_rate_lps: 0.0,

            dripping: [0.0; 4],
            boiled_off_l: 0.0,

            funnel_at: None,

            pouring_active: false,
            active_pour_kind: None,
            drip_sound_accum: 0.0,
            spawned_service_nodes: false,
        }
    }
}

impl VehicleFluids {
    pub fn active_fuel_liters(&self) -> f32 {
        match self.fuel_valve {
            FuelTankSelect::Left => self.fuel_left_liters,
            FuelTankSelect::Right => self.fuel_right_liters,
            FuelTankSelect::Off => 0.0,
        }
    }

    pub fn consume_active_fuel(&mut self, liters: f32) -> bool {
        match self.fuel_valve {
            FuelTankSelect::Left => {
                if self.fuel_left_liters > 0.001 {
                    self.fuel_left_liters = (self.fuel_left_liters - liters).max(0.0);
                    true
                } else {
                    false
                }
            }
            FuelTankSelect::Right => {
                if self.fuel_right_liters > 0.001 {
                    self.fuel_right_liters = (self.fuel_right_liters - liters).max(0.0);
                    true
                } else {
                    false
                }
            }
            FuelTankSelect::Off => false,
        }
    }

    /// Every litre the van holds, with what is about to drip from it.
    pub fn total_liters(&self) -> f32 {
        self.oil_liters
            + self.coolant_liters
            + self.fuel_left_liters
            + self.fuel_right_liters
            + self.dripping.iter().sum::<f32>()
    }
}

/// Gravity-driven slender droplet spawned from pouring canisters or leaking engine fittings.
#[derive(Component)]
pub struct FluidDroplet {
    pub kind: FluidKind,
    pub vel: Vec3,
    pub volume_l: f32,
    pub age: f32,
}

/// When a drop last reached a slick, seconds since start.
#[derive(Component)]
struct LastFed(f32);

/// A slick fed this lately has a leak over it and is not folded into another.
const PUDDLE_FRESH_S: f32 = 5.0;

/// Organic feathered glossy wet puddle decal grown by falling droplets (cleanable with `Item_Rag`).
#[derive(Component, Debug, Clone)]
pub struct SpillDecal {
    pub kind: FluidKind,
    /// What lies here.
    pub litres: f32,
    /// Across it, from `puddle_radius`; along it, this times `aspect`.
    pub radius: f32,
    pub aspect: f32,
}

/// Marker for the physical oil drain pan entity so droplets falling under the oil pan fill it.
#[derive(Component)]
pub struct OilDrainPanMarker;

#[derive(Resource)]
pub struct FluidAssets {
    drop_mesh: Handle<Mesh>,
    puddle_mesh: Handle<Mesh>,
    oil_drop_mat: Handle<StandardMaterial>,
    coolant_drop_mat: Handle<StandardMaterial>,
    fuel_drop_mat: Handle<StandardMaterial>,
    /// 4 distinct organic irregular feathered puddle RGBA textures per fluid type (NO circles or rings!).
    oil_puddle_mats: [Handle<StandardMaterial>; 4],
    coolant_puddle_mats: [Handle<StandardMaterial>; 4],
    fuel_puddle_mats: [Handle<StandardMaterial>; 4],
    /// A cylinder one metre long and one in radius, for the film on the dipstick and its marks.
    rod_mesh: Handle<Mesh>,
    film_mat: Handle<StandardMaterial>,
    mark_mat: Handle<StandardMaterial>,
}

/// Unified fluids, gravity liquid streams, leaks, drain-pan catching, and organic wet puddles.
pub struct FluidSystemPlugin;

impl Plugin for FluidSystemPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<VehicleFluids>()
            .add_systems(Startup, setup_fluid_assets)
            .add_systems(
                Update,
                (
                    spawn_vehicle_service_points,
                    gate_service_points,
                    tick_fluid_leaks_and_streams,
                    simulate_droplets_and_puddles,
                    update_fluid_levels,
                    wet_the_dipstick,
                ),
            );
    }
}

fn hash2(ix: i32, iy: i32, seed: u32) -> f32 {
    let mut n = (ix as u32)
        .wrapping_mul(374_761_393)
        .wrapping_add((iy as u32).wrapping_mul(668_265_263))
        .wrapping_add(seed.wrapping_mul(2_246_822_519));
    n = (n ^ (n >> 13)).wrapping_mul(1_274_126_177);
    ((n ^ (n >> 16)) & 0x00FF_FFFF) as f32 / (0x00FF_FFFF as f32)
}

fn value_noise(x: f32, y: f32, seed: u32) -> f32 {
    let ix = x.floor() as i32;
    let iy = y.floor() as i32;
    let fx = x - ix as f32;
    let fy = y - iy as f32;
    let u = fx * fx * (3.0 - 2.0 * fx);
    let v = fy * fy * (3.0 - 2.0 * fy);
    let a = hash2(ix, iy, seed);
    let b = hash2(ix + 1, iy, seed);
    let c = hash2(ix, iy + 1, seed);
    let d = hash2(ix + 1, iy + 1, seed);
    (a * (1.0 - u) + b * u) * (1.0 - v) + (c * (1.0 - u) + d * u) * v
}

fn fbm(x: f32, y: f32, seed: u32) -> f32 {
    value_noise(x, y, seed) * 0.52
        + value_noise(x * 2.07 + 4.3, y * 2.07 - 1.9, seed + 17) * 0.28
        + value_noise(x * 4.13 - 2.7, y * 4.13 + 3.1, seed + 53) * 0.14
        + value_noise(x * 8.21 + 1.1, y * 8.21 - 5.4, seed + 97) * 0.06
}

/// Generates a 256×256 irregular multi-lobed organic wet puddle RGBA texture with soft feathered
/// edges, zero circular ring artifacts, subtle thin-film iridescence for oil, and satellite drops!
fn build_organic_puddle_image(kind: FluidKind, seed: u32) -> Image {
    let size = 256usize;
    let mut data = vec![0u8; size * size * 4];

    // 4 random lobe harmonics per puddle variant so every oil slick has a unique organic silhouette.
    let p1 = hash2(1, 0, seed) * std::f32::consts::TAU;
    let p2 = hash2(2, 0, seed) * std::f32::consts::TAU;
    let p3 = hash2(3, 0, seed) * std::f32::consts::TAU;
    let drops: [(f32, f32, f32); 5] = std::array::from_fn(|k| {
        let ang = hash2(k as i32, 7, seed) * std::f32::consts::TAU;
        let dist = 0.50 + hash2(k as i32, 11, seed) * 0.28;
        let rad = 0.055 + hash2(k as i32, 13, seed) * 0.055;
        (ang.cos() * dist, ang.sin() * dist, rad)
    });

    for py in 0..size {
        for px in 0..size {
            let ux = (px as f32 / (size - 1) as f32) * 2.0 - 1.0;
            let uy = (py as f32 / (size - 1) as f32) * 2.0 - 1.0;
            let ang = uy.atan2(ux);
            let r = (ux * ux + uy * uy).sqrt();

            // Domain-warped organic multi-lobe boundary (completely eliminates concentric ring feel!).
            let warp = fbm(ux * 2.6 + 1.7, uy * 2.6 - 0.8, seed + 3);
            let lobe = 0.54
                + (ang * 2.0 + p1).sin() * 0.09
                + (ang * 3.0 + p2).cos() * 0.075
                + (ang * 5.0 + p3).sin() * 0.035
                + (warp - 0.5) * 0.34;

            let mut cov = ((lobe - r) / 0.14).clamp(0.0, 1.0);
            // Smoothstep feathering.
            cov = cov * cov * (3.0 - 2.0 * cov);

            // Subtle capillary soaked rim outside main puddle (soft darkening halo, no crisp ring).
            let halo_t = ((lobe + 0.10 - r) / 0.16).clamp(0.0, 1.0);
            let halo = halo_t * halo_t * (3.0 - 2.0 * halo_t) * 0.28;

            // Small irregular splash satellite droplets around the main slick.
            let mut drop_cov = 0.0_f32;
            for &(dx, dy, dr) in &drops {
                let d = ((ux - dx).powi(2) + (uy - dy).powi(2)).sqrt();
                let s = ((dr - d) / (dr * 0.45)).clamp(0.0, 1.0);
                drop_cov = drop_cov.max(s * s * (3.0 - 2.0 * s));
            }
            let solid = cov.max(drop_cov);
            let alpha_raw = solid.max(halo);

            // Kill perimeter tightly so quad edges never clip or show straight box borders.
            let edge_fade = ((0.96 - r) / 0.12).clamp(0.0, 1.0);
            let alpha_f = alpha_raw * edge_fade;

            let swirl = fbm(ux * 5.2, uy * 5.2, seed + 41);
            let (mut cr, mut cg, mut cb, max_a) = match kind {
                FluidKind::MotorOil => {
                    // Dense dark used-oil core fading softly to warm amber-brown thin edge + faint sheen!
                    let core = solid;
                    let sheen = ((1.0 - (solid - 0.55).abs() * 3.2).clamp(0.0, 1.0)) * swirl;
                    let r_c = (0.022 * core + 0.085 * (1.0 - core) + sheen * 0.032).clamp(0.0, 1.0);
                    let g_c = (0.018 * core + 0.058 * (1.0 - core) + sheen * 0.048).clamp(0.0, 1.0);
                    let b_c = (0.012 * core + 0.026 * (1.0 - core) + sheen * 0.055).clamp(0.0, 1.0);
                    (r_c, g_c, b_c, 0.96)
                }
                FluidKind::Coolant => {
                    let core = solid;
                    (
                        0.04 + (1.0 - core) * 0.06,
                        0.44 + swirl * 0.14,
                        0.50 + swirl * 0.14,
                        0.82,
                    )
                }
                FluidKind::Gasoline => {
                    let sheen = ((1.0 - (solid - 0.5).abs() * 2.5).clamp(0.0, 1.0)) * swirl;
                    (
                        0.56 + sheen * 0.14,
                        0.52 + sheen * 0.18,
                        0.22 + sheen * 0.24,
                        0.54,
                    )
                }
            };
            // Subtle micro-variation inside the slick so it looks wet and alive, never flat paint.
            let m = 0.88 + swirl * 0.24;
            cr = (cr * m).clamp(0.0, 1.0);
            cg = (cg * m).clamp(0.0, 1.0);
            cb = (cb * m).clamp(0.0, 1.0);

            let idx = (py * size + px) * 4;
            data[idx] = (cr * 255.0) as u8;
            data[idx + 1] = (cg * 255.0) as u8;
            data[idx + 2] = (cb * 255.0) as u8;
            data[idx + 3] = (alpha_f * max_a * 255.0).clamp(0.0, 255.0) as u8;
        }
    }

    Image::new(
        Extent3d {
            width: size as u32,
            height: size as u32,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    )
}

fn setup_fluid_assets(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut images: ResMut<Assets<Image>>,
    mut mats: ResMut<Assets<StandardMaterial>>,
) {
    let make_variants = |kind: FluidKind,
                         seed_base: u32,
                         rough: f32,
                         imgs: &mut Assets<Image>,
                         ms: &mut Assets<StandardMaterial>|
     -> [Handle<StandardMaterial>; 4] {
        std::array::from_fn(|k| {
            let tex = imgs.add(build_organic_puddle_image(kind, seed_base + k as u32 * 101));
            ms.add(StandardMaterial {
                base_color: Color::WHITE,
                base_color_texture: Some(tex),
                perceptual_roughness: rough,
                reflectance: 0.92,
                clearcoat: 0.92,
                clearcoat_perceptual_roughness: 0.05,
                alpha_mode: AlphaMode::Blend,
                ..default()
            })
        })
    };

    let oil_puddle_mats = make_variants(FluidKind::MotorOil, 452, 0.055, &mut images, &mut mats);
    let coolant_puddle_mats = make_variants(FluidKind::Coolant, 811, 0.075, &mut images, &mut mats);
    let fuel_puddle_mats = make_variants(FluidKind::Gasoline, 1297, 0.045, &mut images, &mut mats);

    commands.insert_resource(FluidAssets {
        drop_mesh: meshes.add(Sphere::new(0.011)),
        // Flat horizontal quad — ZERO cylinder wall/rim so puddles NEVER look like floating rings/donuts!
        puddle_mesh: meshes.add(Plane3d::default().mesh().size(2.0, 2.0)),
        oil_drop_mat: mats.add(StandardMaterial {
            base_color: FluidKind::MotorOil.color(),
            perceptual_roughness: 0.06,
            reflectance: 0.92,
            metallic: 0.10,
            ..default()
        }),
        coolant_drop_mat: mats.add(StandardMaterial {
            base_color: FluidKind::Coolant.color(),
            perceptual_roughness: 0.05,
            reflectance: 0.88,
            alpha_mode: AlphaMode::Blend,
            ..default()
        }),
        fuel_drop_mat: mats.add(StandardMaterial {
            base_color: FluidKind::Gasoline.color(),
            perceptual_roughness: 0.04,
            reflectance: 0.90,
            alpha_mode: AlphaMode::Blend,
            ..default()
        }),
        oil_puddle_mats,
        coolant_puddle_mats,
        fuel_puddle_mats,
        rod_mesh: meshes.add(Cylinder::new(1.0, 1.0)),
        film_mat: mats.add(StandardMaterial {
            base_color: Color::srgb(0.22, 0.11, 0.01),
            perceptual_roughness: 0.08,
            ..default()
        }),
        mark_mat: mats.add(StandardMaterial {
            base_color: Color::srgb(0.85, 0.05, 0.02),
            perceptual_roughness: 0.4,
            ..default()
        }),
    });
}

/// Spawns physical sensor markers attached to `UAZ452_Bukhanka_Root` for service points.
pub(crate) fn spawn_vehicle_service_points(
    mut commands: Commands,
    mut fluids: ResMut<VehicleFluids>,
    registry: Res<BukhankaRegistry>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut mats: ResMut<Assets<StandardMaterial>>,
) {
    if fluids.spawned_service_nodes {
        return;
    }
    // The anchors are known once the whole van is loaded.
    let Some(root) = registry.root.filter(|_| registry.vehicle_ready) else {
        return;
    };
    fluids.spawned_service_nodes = true;

    let yellow = mats.add(StandardMaterial {
        base_color: Color::srgb(0.84, 0.72, 0.18),
        perceptual_roughness: 0.55,
        ..default()
    });

    // Each on its anchor; the places are for a van exported without one (front = +Z, up = +Y).
    // A filler is as wide as the widest aim that still finds it with the funnel in.
    let points = [
        (ServicePointKind::OilFiller, "Oil Filler Cap", "Anchor_OilFiller", Vec3::new(0.0, 1.226, 1.265)),
        (ServicePointKind::OilDipstick, "Oil Dipstick", "Anchor_Dipstick", Vec3::new(-0.24, 1.06, 0.88)),
        (ServicePointKind::RadiatorCap, "Radiator Cap", "Anchor_RadiatorCap", Vec3::new(0.125, 1.185, 1.81)),
        (ServicePointKind::FuelFillerLeft, "Left Fuel Tank Neck", "Anchor_FuelFiller_L", super::body_layout::FUEL_FILLER_LEFT),
        (ServicePointKind::FuelFillerRight, "Right Fuel Tank Neck", "Anchor_FuelFiller_R", super::body_layout::FUEL_FILLER_RIGHT),
    ];

    for (kind, label, anchor, fallback) in points {
        let pos = registry.anchor_or(anchor, fallback);
        // The exported dipstick has its own mesh: its point sits on it, unseen and no wider than
        // the part.
        let stick = kind == ServicePointKind::OilDipstick;
        let exported = stick && registry.anchors_by_name.contains_key(anchor);
        let mut ec = commands.spawn((
            Name::new(label),
            FluidServicePoint { kind },
            RigidBody::Static,
            Sensor,
            CollisionLayers::new(
                super::inventory::SimLayer::Vehicle,
                [super::inventory::SimLayer::Player],
            ),
            Collider::sphere(if exported { 0.06 } else { FUNNEL_CATCH_M + 0.01 }),
            Transform::from_translation(pos),
        ));
        if stick && !exported {
            ec.insert((Mesh3d(meshes.add(Cylinder::new(0.015, 0.14))), MeshMaterial3d(yellow.clone())));
        }
        let ent = ec.id();
        commands.entity(root).add_child(ent);
    }
}

/// A service point of a part takes no ray once the part is off the van, nor do those under the
/// doghouse while its cover is on.
pub(crate) fn gate_service_points(
    mut commands: Commands,
    registry: Res<BukhankaRegistry>,
    parts_q: Query<(&DetachablePart, Option<&HingePart>)>,
    points_q: Query<(Entity, &FluidServicePoint, Has<ColliderDisabled>, &GlobalTransform)>,
    mut fluids: ResMut<VehicleFluids>,
    mut items: Query<&mut super::inventory::PhysicalItem>,
) {
    let part = |name: &str| registry.parts_by_name.get(name).and_then(|&e| parts_q.get(e).ok());
    let covered = part("Part_Body_EngineDoghouse")
        .is_some_and(|(p, hinge)| p.installed && hinge.is_none_or(|h| !h.is_open));
    for (ent, point, disabled, at) in &points_q {
        let (name, under_cover) = match point.kind {
            ServicePointKind::OilDipstick => ("Part_UMZ417_Dipstick", true),
            ServicePointKind::OilFiller => ("Part_UMZ417_ValveCover", true),
            ServicePointKind::RadiatorCap => ("Part_UMZ417_Radiator", false),
            ServicePointKind::FuelFillerLeft => ("Part_Fuel_Tank_Left", false),
            ServicePointKind::FuelFillerRight => ("Part_Fuel_Tank_Right", false),
            ServicePointKind::WasteDrum => continue,
        };
        let shut = part(name).is_some_and(|(p, _)| !p.installed) || (under_cover && covered);
        // A funnel cannot be reached in a filler that is shut, so it drops out.
        if shut && let Some((_, funnel)) = fluids.funnel_at.filter(|&(k, _)| k == point.kind) {
            fluids.funnel_at = None;
            if let Ok(mut item) = items.get_mut(funnel) {
                item.stowed_in = None;
            }
            commands.entity(funnel).remove::<(ChildOf, super::storage::Stowed)>();
            super::detach::let_go(&mut commands, funnel, Transform::from_translation(at.translation() + Vec3::Y * 0.15));
        }
        if shut != disabled {
            if shut {
                commands.entity(ent).insert(ColliderDisabled);
            } else {
                commands.entity(ent).remove::<ColliderDisabled>();
            }
        }
    }
}

/// Litres per second through the open drain hole with the sump this full, 0..1.
pub fn drain_flow_lps(level: f32) -> f32 {
    0.14 * level.clamp(0.0, 1.0).sqrt()
}

/// A fastener slacker than this lets its joint leak.
pub const LEAKS_BELOW: f32 = 0.65;

/// What a slack fastener holds shut.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Joint {
    Drain,
    Oil,
    Coolant,
    Pump,
    TankLeft,
    TankRight,
}

/// The joint this fastener holds, if fluid stands behind it.
pub fn joint_of(bolt: &BoltSocket) -> Option<Joint> {
    let named = |part: &str| bolt.name.contains(part);
    Some(if named("DrainPlug") {
        Joint::Drain
    } else if named("OilPan") || named("OilFilter") {
        Joint::Oil
    } else if bolt.is_hose_clamp || named("_Rad_") {
        Joint::Coolant
    } else if named("FuelPump") {
        Joint::Pump
    } else if named("TankStrap_L") {
        Joint::TankLeft
    } else if named("TankStrap_R") {
        Joint::TankRight
    } else {
        return None;
    })
}

/// Litres per second lost as `[oil, coolant, left tank, right tank]` through slack fasteners, the
/// drain hole and the openings of parts that are off the van. `oil_level` is the share of a full
/// sump; what the fuel pump spills comes from the `drawn` tank; `off` is true for a part that was
/// removed.
fn leak_rates<'a>(
    oil_level: f32,
    drawn: FuelTankSelect,
    bolts: impl IntoIterator<Item = &'a BoltSocket>,
    off: impl Fn(&str) -> bool,
) -> [f32; 4] {
    let (mut oil, mut coolant, mut pump, mut left, mut right) = (0u32, 0u32, 0u32, 0u32, 0u32);
    let mut drain = off("Part_UMZ417_DrainPlug");
    for b in bolts {
        if b.tightness >= LEAKS_BELOW {
            continue;
        }
        match joint_of(b) {
            Some(Joint::Drain) => drain = true,
            Some(Joint::Oil) => oil += 1,
            Some(Joint::Coolant) => coolant += 1,
            Some(Joint::Pump) => pump += 1,
            Some(Joint::TankLeft) => left += 1,
            Some(Joint::TankRight) => right += 1,
            None => {}
        }
    }
    let open_hoses = ["Part_UMZ417_RadiatorHose_Upper", "Part_UMZ417_RadiatorHose_Lower"]
        .into_iter()
        .filter(|n| off(n))
        .count();
    let lost_with = |part: &str, lps: f32| if off(part) { lps } else { 0.0 };
    let oil = if drain { drain_flow_lps(oil_level) } else { 0.0 }
        + oil as f32 * 0.008
        + lost_with("Part_UMZ417_OilFilter_Cartridge", 0.06)
        + lost_with("Part_UMZ417_OilFilterHousing", 0.09)
        // With no pan there is nothing to hold it at all.
        + lost_with("Part_UMZ417_OilPan", 0.6);
    let coolant = coolant as f32 * 0.015 + lost_with("Part_UMZ417_Radiator", 0.18) + open_hoses as f32 * 0.12;
    let pumped = pump as f32 * 0.009 + lost_with("Part_UMZ417_FuelPump_Mech", 0.03);
    // A tank that is off takes its fuel with it: nothing runs out where it was.
    let tank = |straps: u32, side: FuelTankSelect, part: &str| {
        if off(part) { 0.0 } else { straps as f32 * 0.009 + if drawn == side { pumped } else { 0.0 } }
    };
    [
        oil,
        coolant,
        tank(left, FuelTankSelect::Left, "Part_Fuel_Tank_Left"),
        tank(right, FuelTankSelect::Right, "Part_Fuel_Tank_Right"),
    ]
}

/// A falling drop. It is there with or without anything to draw it with.
pub fn spawn_fluid_droplet(
    commands: &mut Commands,
    assets: Option<&Res<FluidAssets>>,
    kind: FluidKind,
    pos: Vec3,
    vel: Vec3,
    volume_l: f32,
) {
    let mut drop = commands.spawn((
        Name::new("FluidDrop"),
        FluidDroplet {
            kind,
            vel,
            volume_l,
            age: 0.0,
        },
        // Slender falling teardrop proportions rather than a chunky floating sphere.
        Transform::from_translation(pos).with_scale(Vec3::new(0.68, 1.85, 0.68)),
    ));
    if let Some(assets) = assets {
        let mat = match kind {
            FluidKind::MotorOil => assets.oil_drop_mat.clone(),
            FluidKind::Coolant => assets.coolant_drop_mat.clone(),
            FluidKind::Gasoline => assets.fuel_drop_mat.clone(),
        };
        drop.insert((Mesh3d(assets.drop_mesh.clone()), MeshMaterial3d(mat)));
    }
}

fn tick_fluid_leaks_and_streams(
    mut commands: Commands,
    time: Res<Time>,
    mut fluids: ResMut<VehicleFluids>,
    registry: Res<BukhankaRegistry>,
    bolts_q: Query<&BoltSocket>,
    parts_q: Query<&DetachablePart>,
    cond_q: Query<&PartCondition>,
    gtf_q: Query<&GlobalTransform>,
    assets: Res<FluidAssets>,
    mut timer: Local<f32>,
) {
    let dt = time.delta_secs();
    let off = |name: &str| {
        registry
            .parts_by_name
            .get(name)
            .and_then(|e| parts_q.get(*e).ok())
            .is_some_and(|p| !p.installed)
    };
    let [oil_lps, coolant_lps, left_lps, right_lps] =
        leak_rates(fluids.oil_liters / fluids.oil_max_liters, fluids.fuel_valve, &bolts_q, off);
    (fluids.oil_leak_rate_lps, fluids.coolant_leak_rate_lps, fluids.fuel_leak_rate_lps) =
        (oil_lps, coolant_lps, left_lps + right_lps);
    let part_of = |name: &str| registry.parts_by_name.get(name).copied();
    if !off("Part_UMZ417_HeadGasket")
        && part_of("Part_UMZ417_HeadGasket").and_then(|e| cond_q.get(e).ok()).is_some_and(|c| c.condition <= 0.0)
    {
        fluids.coolant_leak_rate_lps += BLOWN_GASKET_LPS;
    }
    // With the plug slack or out, the oil leaves where the plug sits.
    let drain_open = off("Part_UMZ417_DrainPlug")
        || bolts_q.iter().any(|b| b.name.contains("DrainPlug") && b.tightness < 0.65);
    let oil_from = if drain_open {
        registry.anchor_or("Anchor_DrainPlug", DRAIN_PLUG)
    } else {
        Vec3::new(0.0, 0.39, 0.96)
    };

    *timer += dt;
    let emit = *timer >= 0.16;
    if emit {
        *timer = 0.0;
    }

    let root_tf = registry
        .root
        .and_then(|r| gtf_q.get(r).ok())
        .map(|g| g.compute_transform())
        .unwrap_or(Transform::IDENTITY);

    // What leaks is taken off the level at once and saved up; each drop then carries all of it.
    let lose = |level: &mut f32, rate: f32| {
        let loss = (rate * dt).clamp(0.0, level.max(0.0));
        *level -= loss;
        loss
    };
    let VehicleFluids {
        oil_liters,
        coolant_liters,
        fuel_left_liters,
        fuel_right_liters,
        coolant_leak_rate_lps,
        dripping,
        ..
    } = &mut *fluids;
    dripping[0] += lose(oil_liters, oil_lps);
    dripping[1] += lose(coolant_liters, *coolant_leak_rate_lps);
    dripping[2] += lose(fuel_left_liters, left_lps);
    dripping[3] += lose(fuel_right_liters, right_lps);

    if emit {
        for (slot, (kind, from)) in [
            (FluidKind::MotorOil, oil_from),
            (FluidKind::Coolant, Vec3::new(0.0, 0.72, 1.66)),
            (FluidKind::Gasoline, Vec3::new(-0.82, 0.45, -0.35)),
            (FluidKind::Gasoline, Vec3::new(0.82, 0.45, -0.35)),
        ]
        .into_iter()
        .enumerate()
        {
            let litres = std::mem::take(&mut fluids.dripping[slot]);
            if litres > 0.0 {
                spawn_fluid_droplet(&mut commands, Some(&assets), kind, root_tf.transform_point(from), Vec3::ZERO, litres);
            }
        }
    }
}

/// How far off a filler's middle the spout may be aimed, by itself and with the funnel in it.
pub const CATCH_M: f32 = 0.04;
pub const FUNNEL_CATCH_M: f32 = 0.12;
/// Share of what is poured into a bare filler that runs down the outside.
pub const SPILL_SHARE: f32 = 0.15;

/// What a tick of pouring takes out of a container: no more than its rate, what it holds, or what
/// there is room for.
pub fn pour_amount(rate_lps: f32, dt: f32, held_l: f32, free_l: f32) -> f32 {
    (rate_lps * dt).min(held_l).min(free_l).max(0.0)
}

/// How far the line of sight passes from `point`, if it is ahead and within `reach`.
pub fn ray_miss(eye: Vec3, forward: Vec3, point: Vec3, reach: f32) -> Option<f32> {
    let to = point - eye;
    let along = to.dot(forward);
    (along > 0.0 && along <= reach).then(|| (to - forward * along).length())
}

impl ServicePointKind {
    /// What goes in here, if anything is poured in at all.
    pub fn takes(self) -> Option<FluidKind> {
        match self {
            Self::OilFiller => Some(FluidKind::MotorOil),
            Self::RadiatorCap => Some(FluidKind::Coolant),
            Self::FuelFillerLeft | Self::FuelFillerRight => Some(FluidKind::Gasoline),
            _ => None,
        }
    }
}

impl VehicleFluids {
    /// Where a filler's fluid goes: the level and how much it holds.
    fn level(&mut self, at: ServicePointKind) -> Option<(&mut f32, f32)> {
        match at {
            // The sump takes more than the upper mark, and the engine burns what is over.
            ServicePointKind::OilFiller => Some((&mut self.oil_liters, OIL_BRIM_L)),
            ServicePointKind::RadiatorCap => Some((&mut self.coolant_liters, self.coolant_max_liters)),
            ServicePointKind::FuelFillerLeft => Some((&mut self.fuel_left_liters, self.fuel_tank_max)),
            ServicePointKind::FuelFillerRight => Some((&mut self.fuel_right_liters, self.fuel_tank_max)),
            _ => None,
        }
    }

    pub fn room_at(&mut self, at: ServicePointKind) -> f32 {
        self.level(at).map_or(0.0, |(level, max)| (max - *level).max(0.0))
    }

    pub fn fill(&mut self, at: ServicePointKind, litres: f32) {
        if let Some((level, _)) = self.level(at) {
            *level += litres;
        }
    }
}

/// Where the drain plug is on a van exported without its anchor.
const DRAIN_PLUG: Vec3 = Vec3::new(0.045, 0.516, 0.88);
/// A drop that has fallen this long lands on the floor wherever it is.
const DROP_LIFE_S: f32 = 8.0;
/// Slicks of one fluid closer than this run together, and there are never more than `PUDDLES_MAX`.
const PUDDLE_MERGE_M: f32 = 0.85;
pub const PUDDLES_MAX: usize = 24;
/// A slick lies this deep, and spreads no wider than `PUDDLE_MAX_M`; what comes after deepens it.
const PUDDLE_DEPTH_M: f32 = 0.002;
const PUDDLE_MAX_M: f32 = 0.68;
/// The quad is this much wider than the slick its texture draws.
const PUDDLE_CORE: f32 = 0.54;
/// Share of its grip a surface keeps under oil, for tyres and boots.
pub const OIL_GRIP: f32 = 0.6;

pub fn puddle_radius(litres: f32) -> f32 {
    (litres.max(0.0) / 1000.0 / (std::f32::consts::PI * PUDDLE_DEPTH_M)).sqrt().min(PUDDLE_MAX_M)
}

/// The most litres a slick this wide holds without being any deeper.
pub fn litres_at_radius(radius: f32) -> f32 {
    std::f32::consts::PI * radius * radius * PUDDLE_DEPTH_M * 1000.0
}

/// How much of the funnel goes down the neck, and how far over it the mouth then stands.
pub const FUNNEL_STEM_M: f32 = 0.10;
pub const FUNNEL_MOUTH_M: f32 = 0.11;
/// Litres one rag holds.
pub const RAG_L: f32 = 1.5;
/// How fast wiping draws in the edge of a slick, m/s.
const WIPE_M_PER_S: f32 = 0.25;

/// What `dt` seconds of wiping take up from a slick of `spill_l` with room for `free_l` in the rag:
/// the ring the edge loses, and the last of a slick too small to see.
pub fn wipe_litres(spill_l: f32, dt: f32, free_l: f32) -> f32 {
    let radius = puddle_radius(spill_l);
    let ring = std::f32::consts::TAU * radius * WIPE_M_PER_S * dt * PUDDLE_DEPTH_M * 1000.0;
    let take = ring.min(spill_l).min(free_l).max(0.0);
    let left = spill_l - take;
    if puddle_radius(left) < 0.06 && left <= free_l - take { spill_l } else { take }
}

/// Scale of the quad and the collider of a slick.
pub fn slick_scale(radius: f32, aspect: f32) -> Vec3 {
    Vec3::new(radius / PUDDLE_CORE, 1.0, radius * aspect / PUDDLE_CORE)
}

/// Whether there is oil at `point`, something that stands or rolls there.
pub fn oil_at<'a>(point: Vec3, slicks: impl IntoIterator<Item = (&'a SpillDecal, &'a Transform)>) -> bool {
    slicks.into_iter().any(|(spill, at)| {
        if spill.kind != FluidKind::MotorOil || (point.y - at.translation.y).abs() > 0.15 {
            return false;
        }
        let local = at.rotation.inverse() * (point - at.translation);
        Vec2::new(local.x / spill.radius, local.z / (spill.radius * spill.aspect)).length() <= 1.0
    })
}

/// The floor a drop falls to at this spot.
fn floor_under(x: f32, z: f32) -> f32 {
    if x.abs() < 0.56 && z > -2.60 && z < 2.90 {
        -1.58
    } else if x.abs() < 5.1 && z > -5.2 && z < 12.2 {
        0.0
    } else {
        terrain_height_at(x, z)
    }
}

fn simulate_droplets_and_puddles(
    mut commands: Commands,
    time: Res<Time>,
    mut drops: Query<(Entity, &mut FluidDroplet, &mut Transform)>,
    mut pans: Query<(Entity, &GlobalTransform, &mut FluidContainer), With<OilDrainPanMarker>>,
    mut puddles: Query<(Entity, &mut SpillDecal, &mut Transform, Option<&mut LastFed>), Without<FluidDroplet>>,
    assets: Res<FluidAssets>,
    mut puddle_counter: Local<u32>,
    // Litres in each pan of something other than what it is named for, and what it held in all
    // when that was counted.
    mut odd: Local<HashMap<Entity, (f32, f32)>>,
) {
    let (dt, now) = (time.delta_secs(), time.elapsed_secs());
    // What reaches the floor this frame, run together before any slick is looked for: one spawned
    // now is not in the query until the next.
    let mut landed: Vec<(FluidKind, Vec3, f32)> = Vec::new();
    let mut land = |kind: FluidKind, x: f32, z: f32, litres: f32| {
        if litres <= 0.0 {
            return;
        }
        let at = Vec3::new(x, floor_under(x, z), z);
        match landed.iter_mut().find(|(k, p, _)| *k == kind && p.distance(at) < PUDDLE_MERGE_M) {
            Some((.., sum)) => *sum += litres,
            None => landed.push((kind, at, litres)),
        }
    };

    for (ent, mut drop, mut tf) in &mut drops {
        drop.age += dt;
        drop.vel.y -= 9.81 * dt;
        let above = tf.translation.y;
        tf.translation += drop.vel * dt;
        let at = tf.translation;

        // Into a drain pan the drop has passed through the mouth of on this step.
        let mut caught = false;
        for (pan_ent, pan_gtf, mut pan) in &mut pans {
            // A pan on its side or upside down holds nothing.
            if pan_gtf.up().y < 0.5 {
                continue;
            }
            let pp = pan_gtf.translation();
            let horiz = Vec2::new(at.x - pp.x, at.z - pp.z).length();
            if horiz < 0.25 && at.y <= pp.y + 0.14 && above >= pp.y - 0.06 {
                let take = drop.volume_l.min(pan.max_liters - pan.liters).max(0.0);
                if take > 0.0 {
                    let (other, held) = odd.entry(pan_ent).or_default();
                    // What was poured off since took its share of each with it.
                    if pan.liters < *held {
                        *other *= pan.liters / *held;
                    }
                    if pan.liters <= 0.001 {
                        (pan.kind, *other) = (drop.kind, 0.0);
                    } else if pan.kind != drop.kind {
                        *other += take;
                    }
                    pan.liters += take;
                    if *other * 2.0 > pan.liters {
                        (pan.kind, *other) = (drop.kind, pan.liters - *other);
                    }
                    *held = pan.liters;
                }
                // What does not fit runs over the rim.
                land(drop.kind, at.x, at.z, drop.volume_l - take);
                caught = true;
                break;
            }
        }
        if !caught && at.y > floor_under(at.x, at.z) + 0.01 && drop.age <= DROP_LIFE_S {
            continue;
        }
        if !caught {
            land(drop.kind, at.x, at.z, drop.volume_l);
        }
        commands.entity(ent).despawn();
    }

    let mut count = puddles.iter().count();
    // Slicks folded away this frame: the query still holds them.
    let mut gone: Vec<Entity> = Vec::new();
    for (kind, at, litres) in landed {
        // The nearest slick of this fluid that is close enough to run into.
        let home = puddles
            .iter()
            .filter(|(e, spill, ptf, _)| !gone.contains(e) && spill.kind == kind && ptf.translation.distance(at) < PUDDLE_MERGE_M)
            .map(|(e, _, ptf, _)| (e, ptf.translation.distance(at)))
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(e, _)| e);
        if let Some(home) = home
            && let Ok((_, mut spill, mut ptf, fed)) = puddles.get_mut(home)
        {
            match fed {
                Some(mut fed) => fed.0 = now,
                None => {
                    commands.entity(home).insert(LastFed(now));
                }
            }
            spill.litres += litres;
            spill.radius = puddle_radius(spill.litres);
            ptf.scale = slick_scale(spill.radius, spill.aspect);
            // The slick creeps toward where it is fed, by the share that has just come.
            let share = litres / spill.litres;
            ptf.translation.x = ptf.translation.x.lerp(at.x, share);
            ptf.translation.z = ptf.translation.z.lerp(at.z, share);
            continue;
        }
        // With no room for another, the smallest slick that has a like one is poured into that one,
        // which stays where it is.
        if count >= PUDDLES_MAX {
            let live = || puddles.iter().filter(|(e, ..)| !gone.contains(e));
            let fold = live()
                .filter_map(|(e, spill, ptf, fed)| {
                    let like = live()
                        .filter(|(other, s, ..)| *other != e && s.kind == spill.kind)
                        .map(|(other, _, o, _)| (other, o.translation.distance(ptf.translation)))
                        .min_by(|a, b| a.1.total_cmp(&b.1))?;
                    let fresh = fed.is_some_and(|f| now - f.0 < PUDDLE_FRESH_S);
                    Some((e, like.0, spill.litres, fresh))
                })
                // Those with no leak over them first, the smallest of them.
                .min_by(|a, b| a.3.cmp(&b.3).then(a.2.total_cmp(&b.2)));
            if let Some((small, like, extra, _)) = fold
                && let Ok((_, mut spill, mut ptf, _)) = puddles.get_mut(like)
            {
                spill.litres += extra;
                spill.radius = puddle_radius(spill.litres);
                ptf.scale = slick_scale(spill.radius, spill.aspect);
                commands.entity(small).despawn();
                gone.push(small);
                count -= 1;
            }
        }
        count += 1;
        let id = *puddle_counter;
        *puddle_counter = puddle_counter.wrapping_add(1);
        let yaw = hash2(id as i32, 3, 991) * std::f32::consts::TAU;
        let aspect = 0.82 + hash2(id as i32, 9, 991) * 0.44;
        // A hair above the floor, and no two quite level.
        let impact = at + Vec3::Y * (0.004 + (id % 16) as f32 * 0.0007);
        spawn_puddle(&mut commands, &assets, Slick { kind, litres, aspect, at: impact, yaw }, id, now);
    }
}

/// A slick on the ground, as it is first spilt or as a save had it.
#[derive(Debug, Clone, Copy)]
pub struct Slick {
    pub kind: FluidKind,
    pub litres: f32,
    pub aspect: f32,
    pub at: Vec3,
    pub yaw: f32,
}

/// `id` picks one of the four looks; `now` is when it was last added to.
pub fn spawn_puddle(commands: &mut Commands, assets: &FluidAssets, slick: Slick, id: u32, now: f32) {
    let Slick { kind, litres, aspect, at, yaw } = slick;
    let variant = (id as usize) % 4;
    let mat = match kind {
        FluidKind::MotorOil => assets.oil_puddle_mats[variant].clone(),
        FluidKind::Coolant => assets.coolant_puddle_mats[variant].clone(),
        FluidKind::Gasoline => assets.fuel_puddle_mats[variant].clone(),
    };
    let radius = puddle_radius(litres);
    commands.spawn((
        Name::new(format!("FluidSpill_{kind:?}")),
        SpillDecal { kind, litres, radius, aspect },
        LastFed(now),
        Mesh3d(assets.puddle_mesh.clone()),
        MeshMaterial3d(mat),
        Sensor,
        CollisionLayers::new(super::inventory::SimLayer::Vehicle, [super::inventory::SimLayer::Player]),
        // Scaled with the quad, it is as wide as what is seen.
        Collider::cylinder(PUDDLE_CORE, 0.025),
        Transform::from_translation(at)
            .with_rotation(Quat::from_rotation_y(yaw))
            .with_scale(slick_scale(radius, aspect)),
    ));
}

/// Public helper for `PhysicalInventoryPlugin` pouring streams.
pub fn spawn_pour_stream(
    commands: &mut Commands,
    assets: Option<&Res<FluidAssets>>,
    kind: FluidKind,
    origin: Vec3,
    forward: Vec3,
    liters: f32,
) {
    spawn_fluid_droplet(commands, assets, kind, origin, forward * 0.55 + Vec3::new(0.0, -0.35, 0.0), liters);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn slack(name: &str) -> BoltSocket {
        BoltSocket {
            name: name.to_owned(),
            wrench_mm: 10,
            tightness: 0.0,
            occupied: true,
            bolt_entity: None,
            rest_local_pos: Vec3::ZERO,
            rest_local_rot: Quat::IDENTITY,
            parent_part: None,
            is_wheel_lug: None,
            // As the loader sets it.
            is_hose_clamp: name.contains("Clamp") || name.contains("Hose"),
        }
    }

    #[test]
    fn the_new_sockets_leak_the_right_fluid() {
        let on = |_: &str| false;
        let from = |drawn, name: &str| leak_rates(1.0, drawn, &[slack(name)], on);
        let one = |name: &str| from(FuelTankSelect::Left, name);
        for end in ["Upper_01", "Upper_02", "Lower_01", "Lower_02"] {
            assert_eq!(one(&format!("Socket_Bolt_M6_HoseClamp_{end}")), [0.0, 0.015, 0.0, 0.0]);
        }
        assert_eq!(one("Socket_Bolt_M10_DrainPlug"), [0.14, 0.0, 0.0, 0.0]);
        assert_eq!(one("Socket_Bolt_M8_Rad_CM1_L"), [0.0, 0.015, 0.0, 0.0]);
        // Each tank leaks its own fuel; the pump spills what it is drawing.
        assert_eq!(one("Socket_Bolt_M8_TankStrap_R_01"), [0.0, 0.0, 0.0, 0.009]);
        assert_eq!(one("Socket_Bolt_M8_TankStrap_L_02"), [0.0, 0.0, 0.009, 0.0]);
        assert_eq!(one("Socket_Bolt_M8_FuelPump_01"), [0.0, 0.0, 0.009, 0.0]);
        assert_eq!(from(FuelTankSelect::Right, "Socket_Bolt_M8_FuelPump_01"), [0.0, 0.0, 0.0, 0.009]);
        assert_eq!(from(FuelTankSelect::Off, "Socket_Bolt_M8_FuelPump_01"), [0.0; 4]);
        let mut tight = slack("Socket_Bolt_M10_DrainPlug");
        tight.tightness = 1.0;
        assert_eq!(leak_rates(1.0, FuelTankSelect::Left, &[tight], on), [0.0; 4]);
        let without = |part: &str| leak_rates(1.0, FuelTankSelect::Left, [], |n| n == part);
        let left_off = [slack("Socket_Bolt_M8_TankStrap_L_01"), slack("Socket_Bolt_M8_FuelPump_01")];
        assert_eq!(leak_rates(1.0, FuelTankSelect::Left, &left_off, |n| n == "Part_Fuel_Tank_Left"), [0.0; 4]);
        for (part, lost) in [
            ("Part_UMZ417_DrainPlug", [0.14, 0.0, 0.0, 0.0]),
            ("Part_UMZ417_OilFilter_Cartridge", [0.06, 0.0, 0.0, 0.0]),
            ("Part_UMZ417_OilPan", [0.6, 0.0, 0.0, 0.0]),
            ("Part_UMZ417_RadiatorHose_Lower", [0.0, 0.12, 0.0, 0.0]),
            ("Part_UMZ417_FuelPump_Mech", [0.0, 0.0, 0.03, 0.0]),
        ] {
            assert_eq!(without(part), lost, "{part}");
        }
    }
}
