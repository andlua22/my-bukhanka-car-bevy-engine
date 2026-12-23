//! What the van throws into the air: exhaust, steam, flung oil, sparks, and the spray off its
//! wheels. Plain spheres that fade through a few shared materials; no more than `MAX_PARTICLES`.

use avian3d::prelude::PhysicsSystems;
use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use bevy::transform::helper::TransformHelper;

use super::assets::{BukhankaRegistry, DetachablePart};
use super::drivetrain::DrivetrainState;
use super::engine_heat::CRANK_PARTS;
use super::engine_sim::EngineSimState;
use super::environment::{MudPatchZones, on_garage_pad};
use super::flexible_wiring::{FlexibleWiringState, GROUND, Harness};
use super::fluids::VehicleFluids;
use super::gearbox_sim::{GearboxState, PartCondition};
use super::surface::{Surface, SurfaceState, sample};
use super::suspension_physics::SuspensionState;
use super::wheels::WHEEL_SPECS;

pub const MAX_PARTICLES: usize = 160;
/// Steps a puff fades through.
const FADE_STEPS: usize = 8;
const PUFF_EVERY_S: f32 = 0.09;
/// How long a spark lights what is round it, and how many may at once.
const SPARK_LIGHT_S: f32 = 0.04;
const SPARK_LIGHTS_MAX: usize = 4;

/// The tail pipe blows out sideways, to the passenger side and a little back, in vehicle space.
const EXHAUST_DIR: Vec3 = Vec3::new(-0.92, -0.08, -0.39);
const EXHAUST_TIP: Vec3 = Vec3::new(-0.762, 0.415, -1.801);
/// Where it comes out with the tail pipe off, and with the silencer off too, both backward.
const SILENCER_OUTLET: Vec3 = Vec3::new(-0.295, 0.44, -0.72);
const DOWNPIPE_OUTLET: Vec3 = Vec3::new(-0.295, 0.44, -0.16);

/// Below this much oil there is none to burn; above the other the crank churns it up the bores.
const OIL_TO_BURN_L: f32 = 0.8;
pub const OIL_OVERFULL_L: f32 = 5.7;
/// A piston worn past this lets oil by.
const WORN_PISTON: f32 = 0.6;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Puff {
    White,
    Black,
    Blue,
    Mud,
    Snow,
    Dust,
    Water,
    Oil,
}

impl Puff {
    const ALL: [Self; 8] = [
        Self::White,
        Self::Black,
        Self::Blue,
        Self::Mud,
        Self::Snow,
        Self::Dust,
        Self::Water,
        Self::Oil,
    ];

    fn color(self) -> (f32, f32, f32, f32) {
        match self {
            Self::White => (0.86, 0.87, 0.89, 0.42),
            Self::Black => (0.03, 0.03, 0.03, 0.80),
            Self::Blue => (0.34, 0.45, 0.66, 0.48),
            Self::Mud => (0.28, 0.21, 0.14, 0.85),
            Self::Snow => (0.93, 0.95, 0.98, 0.70),
            Self::Dust => (0.56, 0.47, 0.34, 0.40),
            Self::Water => (0.70, 0.76, 0.82, 0.34),
            Self::Oil => (0.07, 0.05, 0.03, 0.85),
        }
    }
}

/// Which of the fading materials a puff of this age wears.
pub fn alpha_step(age: f32, max_age: f32) -> usize {
    ((age / max_age * FADE_STEPS as f32) as usize).min(FADE_STEPS - 1)
}

/// What comes out of the pipe: blue when it burns oil, black on a rich mixture, white while cold.
/// A warm and healthy engine shows nothing.
pub fn exhaust_smoke(oil_burning: bool, choke: f32, rich: f32, coolant_c: f32, ambient_c: f32) -> Option<Puff> {
    if oil_burning {
        Some(Puff::Blue)
    } else if choke > 0.5 || rich > 0.6 {
        Some(Puff::Black)
    } else if coolant_c < 45.0 || ambient_c < 0.0 {
        Some(Puff::White)
    } else {
        None
    }
}

/// Oil gets into the cylinders past a worn piston, or when the sump is overfilled.
pub fn burns_oil(oil_l: f32, worst_piston: f32) -> bool {
    oil_l > OIL_TO_BURN_L && (worst_piston < WORN_PISTON || oil_l > OIL_OVERFULL_L)
}

/// What a wheel on the ground throws up, and how many puffs of it at a time. `ground_v` is how fast
/// the van moves, `tread_v` how fast the tread does, `slip_lat` how fast it slides sideways.
pub fn spray(surface: Surface, wetness: f32, ground_v: f32, tread_v: f32, slip_lat: f32) -> Option<(Puff, u8)> {
    let ground = surface.churned(wetness);
    let slip = (tread_v - ground_v).abs() + slip_lat.abs();
    let moving = ground_v.abs().max(tread_v.abs());
    let wet_road = matches!(ground, Surface::Asphalt | Surface::WetAsphalt | Surface::Grass) && wetness > 0.3;
    let puff = match ground {
        Surface::Mud if moving > 1.0 => Puff::Mud,
        Surface::PackedSnow | Surface::DeepSnow if moving > 2.0 || slip > 1.0 => Puff::Snow,
        _ if (wet_road || ground == Surface::WetAsphalt) && (moving > 3.0 || slip > 1.5) => Puff::Water,
        Surface::Dirt | Surface::Grass if wetness <= 0.3 && (moving > 2.5 || slip > 1.0) => Puff::Dust,
        _ => return None,
    };
    Some((puff, if slip > 3.0 { 2 } else { 1 }))
}

#[derive(Component)]
pub struct PuffParticle {
    /// `None` for a spark, which does not fade.
    pub kind: Option<Puff>,
    pub vel: Vec3,
    accel: Vec3,
    age: f32,
    max_age: f32,
    grow: f32,
    step: usize,
}

#[derive(Component)]
pub struct SparkLight {
    left: f32,
    vel: Vec3,
}

#[derive(Resource)]
struct FxAssets {
    puff_mesh: Handle<Mesh>,
    spark_mesh: Handle<Mesh>,
    /// By `Puff` and then by fade step.
    fade: Vec<[Handle<StandardMaterial>; FADE_STEPS]>,
    spark: Handle<StandardMaterial>,
}

pub struct ParticleFxPlugin;

impl Plugin for ParticleFxPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, setup_fx_assets).add_systems(
            PostUpdate,
            (step_particles, emit_particles)
                .chain()
                .after(PhysicsSystems::Writeback)
                // Before transforms are propagated, or a new puff is drawn at the origin once.
                .before(bevy::transform::TransformSystems::Propagate),
        );
    }
}

fn setup_fx_assets(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>, mut mats: ResMut<Assets<StandardMaterial>>) {
    let fade = Puff::ALL.map(|puff| {
        let (r, g, b, a) = puff.color();
        std::array::from_fn(|step| {
            mats.add(StandardMaterial {
                base_color: Color::srgba(r, g, b, a * (FADE_STEPS - step) as f32 / FADE_STEPS as f32),
                alpha_mode: AlphaMode::Blend,
                perceptual_roughness: 0.95,
                // Smoke has no surface: a reflection off it draws each sphere as a bubble.
                reflectance: 0.0,
                ..default()
            })
        })
    });
    commands.insert_resource(FxAssets {
        puff_mesh: meshes.add(Sphere::new(0.085)),
        spark_mesh: meshes.add(Cuboid::new(0.012, 0.012, 0.06)),
        fade: fade.into(),
        // Unlit ignores `emissive`, so the glow is in the colour: over 1, for the bloom.
        spark: mats.add(StandardMaterial {
            base_color: Color::linear_rgb(18.0, 12.0, 2.5),
            unlit: true,
            ..default()
        }),
    });
}

/// A number in -1..1 that differs from one call to the next.
fn scatter(seed: &mut u32) -> f32 {
    *seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
    (*seed >> 8) as f32 / (1u32 << 23) as f32 - 1.0
}

/// Spawns while there is room.
struct Spawner<'a, 'w, 's> {
    commands: Commands<'w, 's>,
    assets: &'a FxAssets,
    room: usize,
}

impl Spawner<'_, '_, '_> {
    #[allow(clippy::too_many_arguments)]
    fn puff(&mut self, kind: Puff, at: Vec3, vel: Vec3, accel: Vec3, max_age: f32, size: f32, grow: f32) {
        if self.room == 0 {
            return;
        }
        self.room -= 1;
        self.commands.spawn((
            PuffParticle { kind: Some(kind), vel, accel, age: 0.0, max_age, grow, step: 0 },
            Mesh3d(self.assets.puff_mesh.clone()),
            MeshMaterial3d(self.assets.fade[kind as usize][0].clone()),
            NotShadowCaster,
            Transform::from_translation(at).with_scale(Vec3::splat(size)),
        ));
    }

    fn spark(&mut self, at: Vec3, vel: Vec3) {
        if self.room == 0 {
            return;
        }
        self.room -= 1;
        self.commands.spawn((
            PuffParticle { kind: None, vel, accel: Vec3::NEG_Y * 9.8, age: 0.0, max_age: 0.12, grow: 0.0, step: 0 },
            Mesh3d(self.assets.spark_mesh.clone()),
            MeshMaterial3d(self.assets.spark.clone()),
            NotShadowCaster,
            Transform::from_translation(at)
                .with_rotation(Quat::from_rotation_arc(Vec3::Z, vel.normalize_or(Vec3::Y))),
        ));
    }
}

#[derive(Default)]
struct Emitter {
    puff_in: f32,
    /// Time to the next snap of each live point.
    snap_in: Vec<f32>,
    seed: u32,
}

#[derive(bevy::ecs::system::SystemParam)]
struct VanRead<'w, 's> {
    sim: Res<'w, EngineSimState>,
    fluids: Res<'w, VehicleFluids>,
    registry: Res<'w, BukhankaRegistry>,
    wiring: Res<'w, FlexibleWiringState>,
    harness: Res<'w, Harness>,
    gearbox: Res<'w, GearboxState>,
    suspension: Res<'w, SuspensionState>,
    drive: Res<'w, DrivetrainState>,
    ground: Res<'w, SurfaceState>,
    mud: Res<'w, MudPatchZones>,
    parts: Query<'w, 's, (&'static DetachablePart, Option<&'static PartCondition>)>,
    helper: TransformHelper<'w, 's>,
}

impl VanRead<'_, '_> {
    fn fitted(&self, name: &str) -> Option<(Entity, Option<f32>)> {
        let &e = self.registry.parts_by_name.get(name)?;
        let (part, condition) = self.parts.get(e).ok()?;
        part.installed.then_some((e, condition.map(|c| c.condition)))
    }

    /// Where the exhaust leaves the van and which way, in vehicle space. A van whose pipes the game
    /// never had has them on.
    fn exhaust(&self) -> (Vec3, Vec3) {
        let gone = |name: &str| self.registry.parts_by_name.contains_key(name) && self.fitted(name).is_none();
        if gone("Part_Drive_Muffler") {
            (DOWNPIPE_OUTLET, Vec3::NEG_Z)
        } else if gone("Part_Drive_Tailpipe") {
            (SILENCER_OUTLET, Vec3::NEG_Z)
        } else {
            let tip = self.registry.anchor_or("Anchor_Exhaust_Tip", EXHAUST_TIP);
            (tip, EXHAUST_DIR.normalize())
        }
    }
}

#[allow(clippy::type_complexity)]
fn emit_particles(
    mut commands: Commands,
    time: Res<Time>,
    van: VanRead,
    assets: Res<FxAssets>,
    alive: Query<(), With<PuffParticle>>,
    mut lights: Query<(Entity, &mut SparkLight)>,
    mut state: Local<Emitter>,
) {
    let dt = time.delta_secs();
    let mut burning = 0;
    for (e, mut light) in &mut lights {
        light.left -= dt;
        if light.left <= 0.0 {
            commands.entity(e).despawn();
        } else {
            burning += 1;
        }
    }
    let Some(root) = van.registry.root.and_then(|r| van.helper.compute_global_transform(r).ok()) else {
        return;
    };
    let sim = &van.sim;
    let t = time.elapsed_secs();
    let room = MAX_PARTICLES.saturating_sub(alive.iter().count());
    let mut out = Spawner { commands, assets: &assets, room };

    // Sparks: from every live end that hangs loose, each snapping in its own time. They ride with
    // the van, and the wires' ends are those of the frame before.
    let riding = root.rotation() * Vec3::Z * sim.veh_speed;
    let mut live: Vec<Vec3> = van.wiring.live_sparks.iter().map(|&at| at + riding * dt).collect();
    let shorted = van.harness.made("Conn_Battery_Pos", "Conn_Battery_Neg") && sim.battery_volts > 1.0;
    let loose_clamp = sim.spark_wire_short
        && sim.starter_cranking
        && !van.harness.made("Conn_Battery_Pos", "Conn_Battery_Neg")
        && van.harness.made("Conn_Battery_Neg", GROUND);
    if shorted || loose_clamp {
        let post = van.registry.anchors_by_name.get("Conn_Battery_Pos").map(|a| a.vehicle);
        let post = van
            .registry
            .connectors_by_name
            .get("Conn_Battery_Pos")
            .and_then(|&e| van.helper.compute_global_transform(e).ok())
            .map_or_else(
                || root.transform_point(post.unwrap_or(Vec3::new(0.495, 0.988, 0.67))),
                |g| g.translation(),
            );
        live.push(post);
    }
    state.snap_in.resize(live.len(), 0.0);
    for (i, &at) in live.iter().enumerate() {
        state.snap_in[i] -= dt;
        if state.snap_in[i] > 0.0 {
            continue;
        }
        state.snap_in[i] = 0.21 + 0.09 * scatter(&mut state.seed);
        for _ in 0..3 {
            let vel = Vec3::new(scatter(&mut state.seed), 0.5 + scatter(&mut state.seed), scatter(&mut state.seed)) * 1.4;
            out.spark(at, riding + vel);
        }
        if burning < SPARK_LIGHTS_MAX {
            burning += 1;
            out.commands.spawn((
                SparkLight { left: SPARK_LIGHT_S, vel: riding },
                PointLight {
                    color: Color::srgb(1.0, 0.82, 0.35),
                    intensity: 30_000.0,
                    range: 1.2,
                    shadow_maps_enabled: false,
                    ..default()
                },
                Transform::from_translation(at),
            ));
        }
    }

    state.puff_in -= dt;
    if state.puff_in > 0.0 {
        return;
    }
    state.puff_in = PUFF_EVERY_S;
    let turn = root.rotation();
    let jitter = |seed: &mut u32, by: f32| Vec3::new(scatter(seed), scatter(seed), scatter(seed)) * by;

    if sim.running {
        let worst = CRANK_PARTS[..4]
            .iter()
            .filter_map(|name| van.fitted(name))
            .filter_map(|(_, condition)| condition)
            .fold(1.0, f32::min);
        let burning_oil = burns_oil(van.fluids.oil_liters, worst);
        // A blown gasket lets coolant into the cylinders, and it leaves as steam.
        let smoke = if sim.gasket_blown {
            Some(Puff::White)
        } else {
            exhaust_smoke(burning_oil, sim.choke, sim.mixture_rich, sim.coolant_temp_c, sim.ambient_temp_c)
        };
        if let Some(smoke) = smoke {
            let (from, dir) = van.exhaust();
            let dir = turn * dir;
            let speed = 1.2 * (0.8 + sim.rpm / 3500.0 * 1.4);
            let vel = dir * speed + Vec3::Y * 0.3 + jitter(&mut state.seed, 0.2);
            out.puff(smoke, root.transform_point(from) + dir * 0.05, vel, Vec3::Y * 0.3, 1.4, 0.6, 1.6);
        }
    }

    // Steam from a boiling radiator, thicker the hotter; none from a dry one.
    if sim.overheating && van.fluids.coolant_liters > 0.05 {
        let boil = ((sim.coolant_temp_c - 105.0) / 20.0).clamp(0.1, 1.0);
        let vel = Vec3::Y * (0.7 + 0.9 * boil) + jitter(&mut state.seed, 0.25);
        let at = root.transform_point(Vec3::new(0.0, 1.32, 1.72));
        out.puff(Puff::White, at, vel, Vec3::ZERO, 0.8 + boil * 1.4, 0.25 + 0.75 * boil, 1.0 + boil * 2.2);
    }

    // With the cover off a turning gearbox flings its oil out.
    if sim.running
        && van.gearbox.open_top()
        && let Some((case, _)) = van.fitted("Part_Drive_Gearbox_4Spd")
        && let Ok(case) = van.helper.compute_global_transform(case)
    {
        for k in 0..3 {
            let ang = t * 11.0 + k as f32 * 2.1;
            let vel = Vec3::new(ang.cos() * 0.7, 0.9, ang.sin() * 0.7);
            out.puff(Puff::Oil, case.translation() + Vec3::Y * 0.14, vel, Vec3::NEG_Y * 6.0, 0.5, 0.12, 0.4);
        }
    }

    // Spray off each wheel that is on the ground.
    let (ahead, right) = (turn * Vec3::Z, turn * Vec3::X);
    for (i, spec) in WHEEL_SPECS.iter().enumerate() {
        let wheel = &van.suspension.wheels[i];
        if !wheel.grounded || !wheel.installed {
            continue;
        }
        let contact = root.transform_point(Vec3::new(spec.mount_local.x, wheel.hub_local_y - spec.radius, spec.mount_local.z));
        let tread = van.drive.wheels[i].omega * spec.radius;
        // The floor under the roof is dry whatever the weather does.
        let (surface, wetness) = if on_garage_pad(contact.x, contact.z) {
            (Surface::Asphalt, 0.0)
        } else {
            (sample(contact.x, contact.z, &van.ground, &van.mud), van.ground.wetness)
        };
        let Some((kind, count)) = spray(surface, wetness, sim.veh_speed, tread, wheel.slip_lat) else {
            continue;
        };
        let slip = (tread - sim.veh_speed).abs();
        let moving = sim.veh_speed.abs().max(tread.abs());
        for _ in 0..count {
            // Thrown the way the tread leaves the ground, carried along by the van.
            let back = -ahead * tread.signum() * (0.3 * moving.min(8.0) + 0.3 * slip.min(6.0));
            let vel = back
                + Vec3::Y * (1.5 + 0.7 * scatter(&mut state.seed))
                + ahead * sim.veh_speed * 0.3
                + right * scatter(&mut state.seed) * 0.6;
            let (accel, size, grow) = match kind {
                Puff::Dust => (Vec3::Y * 0.2, 0.55, 2.2),
                Puff::Water => (Vec3::NEG_Y * 6.0, 0.5, 1.6),
                Puff::Snow => (Vec3::NEG_Y * 6.0, 0.55, 1.0),
                _ => (Vec3::NEG_Y * 9.8, 0.9, 1.4),
            };
            let at = contact - ahead * tread.signum() * 0.25 + Vec3::Y * 0.08;
            out.puff(kind, at, vel, accel, 0.75, size, grow);
        }
    }
}

fn step_particles(
    mut commands: Commands,
    time: Res<Time>,
    assets: Res<FxAssets>,
    mut particles: Query<(Entity, &mut PuffParticle, &mut Transform, &mut MeshMaterial3d<StandardMaterial>)>,
    mut lights: Query<(&SparkLight, &mut Transform), Without<PuffParticle>>,
) {
    let dt = time.delta_secs();
    for (light, mut tf) in &mut lights {
        tf.translation += light.vel * dt;
    }
    for (e, mut p, mut tf, mut material) in &mut particles {
        p.age += dt;
        if p.age >= p.max_age {
            commands.entity(e).despawn();
            continue;
        }
        let accel = p.accel;
        p.vel += accel * dt;
        tf.translation += p.vel * dt;
        if let Some(kind) = p.kind {
            tf.scale = Vec3::splat((tf.scale.x + p.grow * dt).max(0.08));
            let step = alpha_step(p.age, p.max_age);
            if step != p.step {
                p.step = step;
                material.0 = assets.fade[kind as usize][step].clone();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two parameters of one system that clash only show when the system is built.
    #[test]
    fn the_particle_systems_can_be_built() {
        let mut world = World::new();
        IntoSystem::into_system(emit_particles).initialize(&mut world);
        IntoSystem::into_system(step_particles).initialize(&mut world);
    }
}
