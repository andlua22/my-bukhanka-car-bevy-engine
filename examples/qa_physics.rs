//! Runs the real game and measures what Phase 1 promises: the clock's speed, a dry van under the
//! roof while it rains, and the van rolling into the wheel ruts.
//!
//! `cargo run --example qa_physics`

use avian3d::prelude::*;
use bevy::input::InputSystems;
use bevy::prelude::*;
use bevy_atmos::knobs;
use bevy_atmos::time::TimeOfDay;
use bevy_atmos::weather::Weather;
use my_golf_4_car::BukhankaGamePlugin;
use my_golf_4_car::bukhanka::assets::{BukhankaRegistry, BukhankaRoot};
use my_golf_4_car::bukhanka::atmos_weather::{AtmosControlState, VanWetness, WeatherPreset, apply_weather_preset};
use my_golf_4_car::bukhanka::environment::terrain_height_at;
use my_golf_4_car::bukhanka::surface::SurfaceState;
use my_golf_4_car::bukhanka::suspension_physics::{SuspensionState, WHEEL_SPECS};

/// Metres right of the road centre. The ruts are 0.72 m each side of it and so are the wheels, so
/// 0 puts both sides in ruts and +-1.44 puts one side in.
const OFFSETS: [f32; 7] = [-1.84, -1.44, -0.72, 0.0, 0.72, 1.44, 1.84];
const PARK_Z: f32 = 30.0;

#[derive(Resource, Default)]
struct Probe {
    step: usize,
    since: f32,
    since_virtual: f32,
    hours: f32,
}

fn main() {
    App::new()
        .add_plugins(DefaultPlugins.build().disable::<bevy::gilrs::GilrsPlugin>())
        .add_plugins(BukhankaGamePlugin)
        .insert_resource(my_golf_4_car::bukhanka::state::SkipMainMenu)
        .init_resource::<Probe>()
        .add_systems(PreUpdate, ignore_input.after(InputSystems))
        .add_systems(Update, probe)
        .run();
}

/// Keys and clicks meant for other windows must not reach the game.
fn ignore_input(mut keys: ResMut<ButtonInput<KeyCode>>, mut mouse: ResMut<ButtonInput<MouseButton>>) {
    keys.reset_all();
    mouse.reset_all();
}

type Body<'a> = (&'a mut Position, &'a mut Rotation, &'a mut LinearVelocity, &'a mut AngularVelocity);

/// The road's centre line, as in `terrain_height_at`.
fn road(z: f32) -> f32 {
    ((z - 12.0) * 0.055).sin() * 6.5
}

/// Sets the van down along the track, `offset` metres right of its centre.
fn park(offset: f32, (position, rotation, linear, angular): &mut (Mut<Position>, Mut<Rotation>, Mut<LinearVelocity>, Mut<AngularVelocity>)) {
    let yaw = (road(PARK_Z + 0.5) - road(PARK_Z - 0.5)).atan();
    let turn = Quat::from_rotation_y(yaw);
    let at = Vec3::new(road(PARK_Z), 0.0, PARK_Z) + turn * Vec3::X * offset;
    position.0 = Vec3::new(at.x, terrain_height_at(at.x, at.z) + 0.15, at.z);
    rotation.0 = turn;
    linear.0 = Vec3::ZERO;
    angular.0 = Vec3::ZERO;
}

#[allow(clippy::too_many_arguments)]
fn probe(
    mut probe: ResMut<Probe>,
    registry: Res<BukhankaRegistry>,
    real: Res<Time<Real>>,
    virtual_time: Res<Time<Virtual>>,
    mut atmos: ResMut<AtmosControlState>,
    clock: Res<TimeOfDay>,
    weather: Res<Weather>,
    ground: Res<SurfaceState>,
    van_wetness: Res<VanWetness>,
    susp: Res<SuspensionState>,
    mut body: Query<Body, With<BukhankaRoot>>,
    mut commands: Commands,
    mut exit: MessageWriter<AppExit>,
) {
    let now = real.elapsed_secs();
    // Atmos makes its cloud noise for about 12 s after start.
    if !registry.vehicle_ready || now < 22.0 {
        return;
    }
    let Ok(mut van) = body.single_mut() else { return };
    let waited = now - probe.since;
    let next = |probe: &mut Probe| {
        probe.step += 1;
        probe.since = now;
        probe.since_virtual = virtual_time.elapsed_secs();
    };
    match probe.step {
        0 => {
            atmos.time_speed = 6.0;
            apply_weather_preset(&mut atmos, WeatherPreset::Rain);
            atmos.hour = 13.0;
            println!("QA preset: Rain at 13.00, time.speed 6");
            next(&mut probe);
        }
        1 if waited > 5.0 => {
            println!("QA clock: {:.4} h, time.hour knob held: {}", clock.hours, knobs::is_set("time.hour"));
            probe.hours = clock.hours;
            next(&mut probe);
        }
        2 if clock.hours - probe.hours >= 0.10 => {
            println!(
                "QA clock: +0.10 h took {waited:.2} s real, {:.2} s game",
                virtual_time.elapsed_secs() - probe.since_virtual
            );
            println!(
                "QA garage: rain {:.2}, ground wetness {:.2}, van wetness {:.3}, van at ({:.1}, {:.1})",
                weather.rain, ground.wetness, van_wetness.0, van.0.x, van.0.z
            );
            // The handbrake does nothing with nobody in the cab, so on the slope the van is pinned
            // where it is put; height, pitch and roll stay free.
            if let Some(root) = registry.root {
                commands.entity(root).insert(LockedAxes::new().lock_translation_x().lock_translation_z());
            }
            park(0.0, &mut van);
            next(&mut probe);
        }
        3 if waited > 30.0 => {
            println!("QA yard: after 30 s in the rain van wetness {:.3} (expected about 0.50)", van_wetness.0);
            apply_weather_preset(&mut atmos, WeatherPreset::Clear);
            atmos.hour = 9.0;
            park(OFFSETS[0], &mut van);
            next(&mut probe);
        }
        step if step >= 4 && waited > 7.0 => {
            let Some(&offset) = OFFSETS.get(step - 4) else {
                exit.write(AppExit::Success);
                return;
            };
            if step == 4 {
                println!("QA clock after the Clear preset: {:.3} h, knob held: {}", clock.hours, knobs::is_set("time.hour"));
            }
            let (position, rotation) = (van.0.0, van.1.0);
            let (_, pitch, roll) = rotation.to_euler(EulerRot::YXZ);
            // Ground height under each wheel, in the order FL, FR, RL, RR (FL is at -X).
            let under = WHEEL_SPECS.map(|w| {
                let p = position + rotation * w.mount_local;
                terrain_height_at(p.x, p.z)
            });
            let ground_roll = (((under[1] - under[0]) + (under[3] - under[2])) * 0.5 / 1.442).atan();
            println!(
                "QA rut offset {offset:+.2}: body roll {:+.2} deg, ground roll {:+.2} deg, pitch {:+.2} deg, speed {:.3} m/s, grounded {:?}, compression [{}], ground [{}]",
                roll.to_degrees(),
                ground_roll.to_degrees(),
                pitch.to_degrees(),
                van.2.0.length(),
                susp.wheels.map(|w| w.grounded as u8),
                susp.wheels.map(|w| format!("{:.3}", w.compression)).join(" "),
                under.map(|h| format!("{h:.3}")).join(" "),
            );
            if let Some(&following) = OFFSETS.get(step - 3) {
                park(following, &mut van);
            }
            next(&mut probe);
        }
        _ => {}
    }
}
