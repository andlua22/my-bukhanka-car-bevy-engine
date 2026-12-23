use bevy::prelude::*;
use bevy_kira_audio::prelude::*;
use std::f32::consts::{PI, TAU};
use std::path::Path;
use std::time::Duration;

use super::assets::{BukhankaRegistry, HingeKind, HingePart};
use super::engine_sim::EngineSimState;
use super::fluids::VehicleFluids;
use super::inventory::{HandsState, MechanicSfx};

/// Lightweight CPU particle puff (exhaust smoke, overheat steam, oil-burn haze, wiring sparks, mud/dust).
#[derive(Component)]
struct PuffParticle {
    vel: Vec3,
    age: f32,
    max_age: f32,
    grow: f32,
}

#[derive(Resource)]
struct EffectsAssets {
    puff_mesh: Handle<Mesh>,
    spark_mesh: Handle<Mesh>,
    smoke_white: Handle<StandardMaterial>,
    smoke_dark: Handle<StandardMaterial>,
    smoke_blue: Handle<StandardMaterial>,
    mud_spray: Handle<StandardMaterial>,
    spark_mat: Handle<StandardMaterial>,
}

#[derive(Resource, Default)]
struct SoundHandles {
    loaded: bool,
    engine_idle_loop: Handle<AudioSource>,
    engine_load_loop: Handle<AudioSource>,
    starter_loop: Handle<AudioSource>,
    rain_loop: Handle<AudioSource>,
    ratchet: Handle<AudioSource>,
    metal_drop: Handle<AudioSource>,
    door_slam: Handle<AudioSource>,
    pour_glug: Handle<AudioSource>,
    switch_click: Handle<AudioSource>,
    error_buzz: Handle<AudioSource>,
    gear_grind: Handle<AudioSource>,
    air_hiss: Handle<AudioSource>,
    tire_thump: Handle<AudioSource>,
    engine_idle_instance: Option<Handle<AudioInstance>>,
    engine_load_instance: Option<Handle<AudioInstance>>,
    starter_instance: Option<Handle<AudioInstance>>,
    rain_instance: Option<Handle<AudioInstance>>,
    update_accum: f32,
    last_idle_db: f32,
    last_load_db: f32,
    last_starter_db: f32,
    last_rain_db: f32,
}

/// Proper 32-bit LCG PRNG returning strictly bounded values in `[-1.0, 1.0]`.
/// (Replaces the broken 64-bit `usize` shift that saturated audio buffers into solid DC!)
struct Rng32(u32);

impl Rng32 {
    fn next_signed(&mut self) -> f32 {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let u = (self.0 >> 8) as f32 / ((1u32 << 24) as f32);
        u * 2.0 - 1.0
    }
}

/// Removes DC offset, applies seamless wrap-around crossfade if `loop_fade > 0`, and normalizes peak cleanly.
pub(super) fn finalize_audio(samples: &mut [f32], loop_fade: usize, peak_target: f32) {
    if samples.is_empty() {
        return;
    }
    if loop_fade > 0 && loop_fade * 2 < samples.len() {
        let len = samples.len();
        let tail_copy: Vec<f32> = samples[(len - loop_fade)..].to_vec();
        for i in 0..loop_fade {
            let w = i as f32 / loop_fade as f32;
            // Equal-power-like smooth cosine fade from tail into head.
            let c = 0.5 - 0.5 * (w * PI).cos();
            samples[i] = tail_copy[i] * (1.0 - c) + samples[i] * c;
        }
        // Fade final tail cleanly into start value for zero-click wrap.
        let head0 = samples[0];
        let tail_trim = (loop_fade / 6).max(64).min(samples.len() / 8);
        for i in 0..tail_trim {
            let w = i as f32 / tail_trim as f32;
            let idx = len - tail_trim + i;
            samples[idx] = samples[idx] * (1.0 - w) + head0 * w;
        }
    }
    // Strict zero-DC removal!
    let mean = samples.iter().copied().sum::<f32>() / samples.len() as f32;
    let mut max_abs = 0.0_f32;
    for s in samples.iter_mut() {
        *s -= mean;
        max_abs = max_abs.max(s.abs());
    }
    if max_abs > 1e-4 {
        let gain = (peak_target / max_abs).min(4.0);
        for s in samples.iter_mut() {
            *s = (*s * gain).clamp(-0.95, 0.95);
        }
    }
}

/// One-pole low-pass helper (`cutoff_hz` at `sr`).
struct LowPass {
    alpha: f32,
    y: f32,
}

impl LowPass {
    fn new(cutoff_hz: f32, sr: f32) -> Self {
        let rc = 1.0 / (TAU * cutoff_hz.max(10.0));
        let dt = 1.0 / sr;
        Self {
            alpha: (dt / (rc + dt)).clamp(0.001, 0.999),
            y: 0.0,
        }
    }
    fn process(&mut self, x: f32) -> f32 {
        self.y += self.alpha * (x - self.y);
        self.y
    }
}

/// Real-time exhaust smoke, radiator steam, wiring sparks, mud/dust spray,
/// and multi-layer procedural 44.1 kHz `bevy_kira_audio` sound engine.
pub struct EffectsPlugin;

impl Plugin for EffectsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<SoundHandles>()
            .add_systems(Startup, (setup_effect_assets, generate_and_load_wavs))
            .add_systems(
                Update,
                (
                    emit_engine_and_tire_particles,
                    step_particles,
                    update_audio_engine,
                ),
            );
    }
}

fn setup_effect_assets(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut mats: ResMut<Assets<StandardMaterial>>,
) {
    commands.insert_resource(EffectsAssets {
        puff_mesh: meshes.add(Sphere::new(0.085)),
        spark_mesh: meshes.add(Cuboid::new(0.015, 0.015, 0.08)),
        smoke_white: mats.add(StandardMaterial {
            base_color: Color::srgba(0.88, 0.90, 0.92, 0.42),
            alpha_mode: AlphaMode::Blend,
            unlit: false,
            perceptual_roughness: 0.95,
            ..default()
        }),
        smoke_dark: mats.add(StandardMaterial {
            base_color: Color::srgba(0.18, 0.17, 0.16, 0.56),
            alpha_mode: AlphaMode::Blend,
            perceptual_roughness: 0.98,
            ..default()
        }),
        smoke_blue: mats.add(StandardMaterial {
            base_color: Color::srgba(0.32, 0.44, 0.62, 0.46),
            alpha_mode: AlphaMode::Blend,
            perceptual_roughness: 0.95,
            ..default()
        }),
        mud_spray: mats.add(StandardMaterial {
            base_color: Color::srgba(0.28, 0.21, 0.14, 0.85),
            alpha_mode: AlphaMode::Blend,
            perceptual_roughness: 0.85,
            ..default()
        }),
        spark_mat: mats.add(StandardMaterial {
            base_color: Color::srgb(1.0, 0.82, 0.35),
            emissive: LinearRgba::new(18.0, 12.0, 2.5, 1.0),
            unlit: true,
            ..default()
        }),
    });
}

pub(super) fn write_wav_file(path: &Path, sample_rate: u32, samples: &[f32], force: bool) {
    if !force && path.exists() {
        return;
    }
    let data_bytes = (samples.len() * 2) as u32;
    let mut buf = Vec::with_capacity(44 + data_bytes as usize);
    buf.extend_from_slice(b"RIFF");
    buf.extend_from_slice(&(36 + data_bytes).to_le_bytes());
    buf.extend_from_slice(b"WAVE");
    buf.extend_from_slice(b"fmt ");
    buf.extend_from_slice(&16u32.to_le_bytes());
    buf.extend_from_slice(&1u16.to_le_bytes());
    buf.extend_from_slice(&1u16.to_le_bytes());
    buf.extend_from_slice(&sample_rate.to_le_bytes());
    buf.extend_from_slice(&(sample_rate * 2).to_le_bytes());
    buf.extend_from_slice(&2u16.to_le_bytes());
    buf.extend_from_slice(&16u16.to_le_bytes());
    buf.extend_from_slice(b"data");
    buf.extend_from_slice(&data_bytes.to_le_bytes());
    for &s in samples {
        let v = (s.clamp(-1.0, 1.0) * 32767.0) as i16;
        buf.extend_from_slice(&v.to_le_bytes());
    }
    let _ = std::fs::write(path, buf);
}

fn generate_and_load_wavs(asset_server: Res<AssetServer>, mut handles: ResMut<SoundHandles>) {
    let dir = Path::new("assets/audio");
    let _ = std::fs::create_dir_all(dir);
    // Marker file forces clean one-time overwrite of old broken v1 DC-clipped WAVs.
    let marker = dir.join(".audio_v2_44k");
    let force = !marker.exists();
    let sr = 44_100u32;
    let srf = sr as f32;

    if force {
        let mut rng = Rng32(0x452A_178B);

        // 1. UMZ-4178 2.4L OHV Inline-4 DEEP CHUNKY IDLE (4.0s @ 44.1 kHz, exact 112 firing cycles = 28 Hz / 840 RPM).
        let eng_len = (sr * 4) as usize;
        let mut eng = Vec::with_capacity(eng_len);
        let mut lp1 = LowPass::new(260.0, srf);
        let mut lp2 = LowPass::new(420.0, srf);
        let mut intake_lp = LowPass::new(680.0, srf);
        let mut valve_lp = LowPass::new(1650.0, srf);
        let cyl_gain = [1.08_f32, 0.92, 1.03, 0.90];
        let cyl_jitter = [0.00_f32, 0.015, -0.010, 0.008];
        for i in 0..eng_len {
            let t = i as f32 / srf;
            // Slow organic carb idle wobble (+/- 1.2%) locked to 4s integer cycles.
            let wobble = (TAU * 0.50 * t).sin() * 0.010 + (TAU * 1.25 * t).sin() * 0.005;
            let phase_all = t * 28.0 + wobble * 12.0;
            let cyl_idx = (phase_all.floor() as isize).rem_euclid(4) as usize;
            let fp = (phase_all + cyl_jitter[cyl_idx]).rem_euclid(1.0);

            // Asymmetric 4-stroke exhaust blowdown pulse (sharp opening, soft damped rumble tail).
            let blowdown = (1.0 - (-fp * 32.0).exp()) * (-fp * 6.8).exp() * cyl_gain[cyl_idx];
            // Deep tubular exhaust fundamental + harmonic body locked to 28 Hz (14 Hz crank * 2 firings/rev).
            let exh_body = (TAU * 28.0 * t).sin() * 0.24
                + (TAU * 56.0 * t).sin() * 0.44
                + (TAU * 84.0 * t).sin() * 0.24
                + (TAU * 112.0 * t).sin() * 0.16
                + (TAU * 168.0 * t).sin() * 0.06;
            // Soft filtered exhaust breath & carburetor puff modulated by each cylinder stroke.
            let white = rng.next_signed();
            let puff_noise = intake_lp.process(white) * (0.28 + blowdown * 0.85) * 0.65;
            // Subtle warm OHV pushrod/rocker valve tap (very gentle — not metallic ringing!).
            let tick = if fp < 0.045 {
                let vn = valve_lp.process(rng.next_signed());
                vn * (-fp * 85.0).exp() * 0.20
            } else {
                0.0
            };

            let raw = exh_body * (0.42 + blowdown * 0.88) + blowdown * 0.35 + puff_noise;
            let warm = lp2.process(lp1.process(raw));
            eng.push((warm * 2.2 + tick).tanh());
        }
        finalize_audio(&mut eng, (sr / 8) as usize, 0.78);
        write_wav_file(&dir.join("umz417_idle.wav"), sr, &eng, true);

        // 2. UMZ-4178 THROTTLE / LOAD GROWL (4.0s @ 44.1 kHz, exact 224 firing cycles = 56 Hz / 1680 RPM).
        let mut load = Vec::with_capacity(eng_len);
        let mut l_lp1 = LowPass::new(560.0, srf);
        let mut l_lp2 = LowPass::new(980.0, srf);
        let mut l_air = LowPass::new(1450.0, srf);
        let mut l_air_hp = 0.0_f32;
        for i in 0..eng_len {
            let t = i as f32 / srf;
            let phase_all = t * 56.0;
            let cyl_idx = (phase_all.floor() as isize).rem_euclid(4) as usize;
            let fp = phase_all.rem_euclid(1.0);
            let pulse = (1.0 - (-fp * 28.0).exp()) * (-fp * 5.2).exp() * cyl_gain[cyl_idx];
            // Rich cast-iron manifold bark + 2nd/3rd/4th/6th harmonics!
            let bark = (TAU * 56.0 * t).sin() * 0.36
                + (TAU * 112.0 * t).sin() * 0.42
                + (TAU * 168.0 * t).sin() * 0.28
                + (TAU * 224.0 * t).sin() * 0.16
                + (TAU * 336.0 * t).sin() * 0.09;
            // Band-passed K-151 carburetor intake roar!
            let wn = rng.next_signed();
            let air_lp = l_air.process(wn);
            let air_bp = air_lp - l_air_hp;
            l_air_hp = l_air_hp * 0.92 + air_lp * 0.08;
            let raw = bark * (0.45 + pulse * 0.95) + air_bp * (0.45 + pulse * 0.75) * 0.52;
            let smooth = l_lp2.process(l_lp1.process(raw));
            load.push((smooth * 2.05).tanh());
        }
        finalize_audio(&mut load, (sr / 8) as usize, 0.80);
        write_wav_file(&dir.join("umz417_load.wav"), sr, &load, true);

        // 3. Heavy 12V Soviet Starter Cranking (2.0s seamless @ 44.1 kHz, exact 8 compression strokes = 240 RPM).
        let st_len = (sr * 2) as usize;
        let mut st = Vec::with_capacity(st_len);
        let mut st_lp = LowPass::new(520.0, srf);
        for i in 0..st_len {
            let t = i as f32 / srf;
            let stroke = (t * 4.0).fract();
            let lug = 0.26 + 0.74 * (1.0 - (-stroke * 10.0).exp()) * (-stroke * 2.8).exp();
            let pinion = (TAU * (196.0 + lug * 36.0) * t).sin() * 0.18
                + (TAU * (98.0 + lug * 18.0) * t).sin() * 0.42
                + (TAU * (294.0 + lug * 42.0) * t).sin() * 0.08;
            let chug = st_lp.process(rng.next_signed()) * lug * 0.42;
            st.push(((pinion * lug + chug) * 1.45).tanh());
        }
        finalize_audio(&mut st, (sr / 10) as usize, 0.72);
        write_wav_file(&dir.join("starter.wav"), sr, &st, true);

        // 4. Soft natural rain ambience (2.5s seamless @ 44.1 kHz).
        let rn_len = (sr as f32 * 2.5) as usize;
        let mut rn = Vec::with_capacity(rn_len);
        let mut rn_lp1 = LowPass::new(2800.0, srf);
        let mut rn_lp2 = LowPass::new(1400.0, srf);
        for _ in 0..rn_len {
            let raw = rng.next_signed();
            rn.push(rn_lp2.process(rn_lp1.process(raw)) * 0.9);
        }
        finalize_audio(&mut rn, (sr / 4) as usize, 0.42);
        write_wav_file(&dir.join("rain.wav"), sr, &rn, true);

        // 5. Crisp mechanical socket ratchet click-click (0.14s).
        let mut ratch = Vec::with_capacity((sr as f32 * 0.14) as usize);
        let mut r_lp = LowPass::new(3800.0, srf);
        for i in 0..ratch.capacity() {
            let t = i as f32 / srf;
            let c1 = ((TAU * 2250.0 * t).sin() * 0.55 + r_lp.process(rng.next_signed()) * 0.65) * (-t * 110.0).exp();
            let c2 = if t > 0.048 {
                let dt = t - 0.048;
                ((TAU * 2650.0 * dt).sin() * 0.45 + r_lp.process(rng.next_signed()) * 0.55) * (-dt * 125.0).exp() * 0.8
            } else {
                0.0
            };
            ratch.push(c1 + c2);
        }
        finalize_audio(&mut ratch, 0, 0.65);
        write_wav_file(&dir.join("ratchet.wav"), sr, &ratch, true);

        // 6. Solid metal wrench/part drop clang (0.32s).
        let mut cl = Vec::with_capacity((sr as f32 * 0.32) as usize);
        let mut cl_lp = LowPass::new(2400.0, srf);
        for i in 0..cl.capacity() {
            let t = i as f32 / srf;
            let impact = cl_lp.process(rng.next_signed()) * (-t * 95.0).exp() * 0.65;
            let ring = (TAU * 380.0 * t).sin() * 0.35 * (-t * 13.0).exp()
                + (TAU * 795.0 * t).sin() * 0.25 * (-t * 16.0).exp()
                + (TAU * 1340.0 * t).sin() * 0.16 * (-t * 21.0).exp();
            cl.push(impact + ring);
        }
        finalize_audio(&mut cl, 0, 0.72);
        write_wav_file(&dir.join("metal_drop.wav"), sr, &cl, true);

        // 7. Heavy steel Bukhanka door slam (0.28s).
        let mut dr = Vec::with_capacity((sr as f32 * 0.28) as usize);
        let mut dr_lp = LowPass::new(260.0, srf);
        for i in 0..dr.capacity() {
            let t = i as f32 / srf;
            let thump = (TAU * (82.0 - t * 90.0).max(40.0) * t).sin() * (-t * 18.0).exp() * 0.75;
            let body = dr_lp.process(rng.next_signed()) * (-t * 24.0).exp() * 0.9;
            let latch = (TAU * 680.0 * t).sin() * (-t * 85.0).exp() * 0.18;
            dr.push(thump + body + latch);
        }
        finalize_audio(&mut dr, 0, 0.80);
        write_wav_file(&dir.join("door_slam.wav"), sr, &dr, true);

        // 8. Pour glug (0.24s).
        let mut gl = Vec::with_capacity((sr as f32 * 0.24) as usize);
        for i in 0..gl.capacity() {
            let t = i as f32 / srf;
            let env = (t * PI / 0.24).sin();
            let freq = 240.0 + (t / 0.24) * 320.0;
            gl.push((TAU * freq * t).sin() * env * 0.6);
        }
        finalize_audio(&mut gl, 0, 0.50);
        write_wav_file(&dir.join("pour_glug.wav"), sr, &gl, true);

        // 9. Crisp dashboard toggle click (0.06s).
        let mut sw = Vec::with_capacity((sr as f32 * 0.06) as usize);
        let mut sw_lp = LowPass::new(3200.0, srf);
        for i in 0..sw.capacity() {
            let t = i as f32 / srf;
            sw.push((sw_lp.process(rng.next_signed()) * 0.8 + (TAU * 1450.0 * t).sin() * 0.3) * (-t * 135.0).exp());
        }
        finalize_audio(&mut sw, 0, 0.55);
        write_wav_file(&dir.join("switch_click.wav"), sr, &sw, true);

        // 10. Soft low woody/buzz error cue (0.14s — not ear-piercing!).
        let mut bz = Vec::with_capacity((sr as f32 * 0.14) as usize);
        let mut bz_lp = LowPass::new(420.0, srf);
        for i in 0..bz.capacity() {
            let t = i as f32 / srf;
            let s = (TAU * 145.0 * t).sin() * 0.6 + (TAU * 218.0 * t).sin() * 0.3;
            bz.push(bz_lp.process(s) * (-t * 16.0).exp());
        }
        finalize_audio(&mut bz, 0, 0.45);
        write_wav_file(&dir.join("error_buzz.wav"), sr, &bz, true);

        // 11. Metallic gearbox tooth grind (0.38s — zero DC!).
        let mut gr = Vec::with_capacity((sr as f32 * 0.38) as usize);
        let mut gr_lp = LowPass::new(1900.0, srf);
        for i in 0..gr.capacity() {
            let t = i as f32 / srf;
            let saw = ((t * 148.0).fract() * 2.0 - 1.0) * 0.40;
            let chatter = 0.45 + 0.55 * (TAU * 34.0 * t).sin();
            let noise = gr_lp.process(rng.next_signed()) * 0.65;
            gr.push((saw + noise) * chatter * (-t * 5.0).exp());
        }
        finalize_audio(&mut gr, 0, 0.68);
        write_wav_file(&dir.join("gear_grind.wav"), sr, &gr, true);

        // 12. Tire puncture air hiss (1.2s — smooth filtered jet, zero DC!).
        let hs_len = (sr as f32 * 1.2) as usize;
        let mut hs = Vec::with_capacity(hs_len);
        let mut hs_lp = LowPass::new(4200.0, srf);
        let mut hs_dc = 0.0_f32;
        for i in 0..hs_len {
            let raw = hs_lp.process(rng.next_signed());
            let hp = raw - hs_dc;
            hs_dc = hs_dc * 0.94 + raw * 0.06;
            let env = (i as f32 / hs_len as f32 * PI).sin().clamp(0.10, 1.0);
            hs.push(hp * env);
        }
        finalize_audio(&mut hs, 0, 0.45);
        write_wav_file(&dir.join("air_hiss.wav"), sr, &hs, true);

        // 13. Flat tire rubber thump (0.18s).
        let mut th = Vec::with_capacity((sr as f32 * 0.18) as usize);
        for i in 0..th.capacity() {
            let t = i as f32 / srf;
            let f = (72.0 - t * 165.0).max(32.0);
            th.push((TAU * f * t).sin() * (-t * 24.0).exp());
        }
        finalize_audio(&mut th, 0, 0.72);
        write_wav_file(&dir.join("tire_thump.wav"), sr, &th, true);

        let _ = std::fs::write(marker, b"v2");
        info!("Generated clean 44.1kHz DC-free UMZ-417 & workshop WAV assets.");
    }

    handles.engine_idle_loop = asset_server.load("audio/umz417_idle.wav");
    handles.engine_load_loop = asset_server.load("audio/umz417_load.wav");
    handles.starter_loop = asset_server.load("audio/starter.wav");
    handles.rain_loop = asset_server.load("audio/rain.wav");
    handles.ratchet = asset_server.load("audio/ratchet.wav");
    handles.metal_drop = asset_server.load("audio/metal_drop.wav");
    handles.door_slam = asset_server.load("audio/door_slam.wav");
    handles.pour_glug = asset_server.load("audio/pour_glug.wav");
    handles.switch_click = asset_server.load("audio/switch_click.wav");
    handles.error_buzz = asset_server.load("audio/error_buzz.wav");
    handles.gear_grind = asset_server.load("audio/gear_grind.wav");
    handles.air_hiss = asset_server.load("audio/air_hiss.wav");
    handles.tire_thump = asset_server.load("audio/tire_thump.wav");
    handles.last_idle_db = -60.0;
    handles.last_load_db = -60.0;
    handles.last_starter_db = -60.0;
    handles.last_rain_db = -60.0;
    handles.loaded = true;
}

fn emit_engine_and_tire_particles(
    mut commands: Commands,
    time: Res<Time>,
    sim: Res<EngineSimState>,
    fluids: Res<VehicleFluids>,
    registry: Res<BukhankaRegistry>,
    wiring: Res<super::flexible_wiring::FlexibleWiringState>,
    gearbox: Res<super::gearbox_sim::GearboxState>,
    gtf_q: Query<&GlobalTransform>,
    assets: Res<EffectsAssets>,
    mut acc: Local<f32>,
) {
    let dt = time.delta_secs();
    *acc += dt;
    if *acc < 0.09 {
        return;
    }
    *acc = 0.0;

    let root_tf = registry
        .root
        .and_then(|r| gtf_q.get(r).ok())
        .map(|g| g.compute_transform())
        .unwrap_or(Transform::IDENTITY);
    let t = time.elapsed_secs();

    if sim.running {
        let exh_pos = root_tf.transform_point(Vec3::new(-0.62, 0.34, -2.22));
        let back_dir = root_tf.back().as_vec3();
        let mat = if fluids.oil_liters < 1.2 {
            assets.smoke_blue.clone()
        } else if sim.choke > 0.5 || sim.mixture_rich > 0.6 || sim.coolant_temp_c < 45.0 {
            assets.smoke_dark.clone()
        } else {
            assets.smoke_white.clone()
        };
        let speed_mul = 0.8 + (sim.rpm / 3500.0) * 1.4;
        commands.spawn((
            PuffParticle {
                vel: back_dir * (1.2 * speed_mul) + Vec3::new((t * 3.1).sin() * 0.25, 0.55, (t * 2.3).cos() * 0.25),
                age: 0.0,
                max_age: 1.4,
                grow: 1.6,
            },
            Mesh3d(assets.puff_mesh.clone()),
            MeshMaterial3d(mat),
            Transform::from_translation(exh_pos).with_scale(Vec3::splat(0.65)),
        ));
    }

    // Steam from a boiling radiator, thicker the hotter; none from a dry one.
    if sim.overheating && fluids.coolant_liters > 0.05 {
        let boil = ((sim.coolant_temp_c - 105.0) / 20.0).clamp(0.1, 1.0);
        let steam_pos = root_tf.transform_point(Vec3::new(0.0, 1.32, 1.72));
        commands.spawn((
            PuffParticle {
                vel: Vec3::new((t * 4.7).sin() * 0.25, 0.7 + 0.9 * boil, (t * 3.9).cos() * 0.25),
                age: 0.0,
                max_age: 0.8 + boil * 1.4,
                grow: 1.0 + boil * 2.2,
            },
            Mesh3d(assets.puff_mesh.clone()),
            MeshMaterial3d(assets.smoke_white.clone()),
            Transform::from_translation(steam_pos).with_scale(Vec3::splat(0.25 + 0.75 * boil)),
        ));
    }

    // With the cover off a turning gearbox flings its oil out.
    if sim.running
        && gearbox.open_top()
        && let Some(case) = registry.parts_by_name.get("Part_Drive_Gearbox_4Spd").and_then(|&e| gtf_q.get(e).ok())
    {
        for k in 0..3 {
            let ang = t * 11.0 + k as f32 * 2.1;
            commands.spawn((
                PuffParticle {
                    vel: Vec3::new(ang.cos() * 0.7, 0.9, ang.sin() * 0.7),
                    age: 0.0,
                    max_age: 0.5,
                    grow: 0.4,
                },
                Mesh3d(assets.puff_mesh.clone()),
                MeshMaterial3d(assets.mud_spray.clone()),
                Transform::from_translation(case.translation() + Vec3::Y * 0.14).with_scale(Vec3::splat(0.12)),
            ));
        }
    }

    // A live lead hanging off the engine snaps a spark from its end.
    for &sp in &wiring.live_sparks {
        for k in 0..2 {
            let ang = t * 13.0 + k as f32 * 3.1;
            commands.spawn((
                PuffParticle {
                    vel: Vec3::new(ang.cos() * 0.5, 0.25, ang.sin() * 0.5),
                    age: 0.0,
                    max_age: 0.12,
                    grow: -2.0,
                },
                Mesh3d(assets.spark_mesh.clone()),
                MeshMaterial3d(assets.spark_mat.clone()),
                Transform::from_translation(sp).with_scale(Vec3::splat(0.6)),
            ));
        }
    }

    if sim.spark_wire_short && sim.starter_cranking {
        let sp = root_tf.transform_point(Vec3::new(0.45, 0.92, 0.95));
        for k in 0..3 {
            let ang = t * 11.0 + k as f32 * 2.1;
            commands.spawn((
                PuffParticle {
                    vel: Vec3::new(ang.cos() * 2.4, 2.2, ang.sin() * 2.4),
                    age: 0.0,
                    max_age: 0.28,
                    grow: -0.5,
                },
                Mesh3d(assets.spark_mesh.clone()),
                MeshMaterial3d(assets.spark_mat.clone()),
                Transform::from_translation(sp),
            ));
        }
    }

    if sim.veh_speed.abs() > 1.0 && sim.veh_pos.z > 12.0 {
        for rx in [-0.72_f32, 0.72_f32] {
            let wp = root_tf.transform_point(Vec3::new(rx, 0.14, -1.15));
            let mat = if sim.mud_factor > 0.1 {
                assets.mud_spray.clone()
            } else {
                assets.smoke_white.clone()
            };
            commands.spawn((
                PuffParticle {
                    vel: Vec3::new((t * 7.1 + rx).sin() * 0.5, 0.95, (t * 5.2).cos() * 0.5),
                    age: 0.0,
                    max_age: 0.75,
                    grow: 1.5,
                },
                Mesh3d(assets.puff_mesh.clone()),
                MeshMaterial3d(mat),
                Transform::from_translation(wp).with_scale(Vec3::splat(if sim.mud_factor > 0.1 { 0.55 } else { 0.95 })),
            ));
        }
    }
}

fn step_particles(
    mut commands: Commands,
    time: Res<Time>,
    mut q: Query<(Entity, &mut PuffParticle, &mut Transform)>,
) {
    let dt = time.delta_secs();
    for (e, mut p, mut tf) in &mut q {
        p.age += dt;
        if p.age >= p.max_age {
            commands.entity(e).despawn();
            continue;
        }
        tf.translation += p.vel * dt;
        let s = (tf.scale.x + p.grow * dt).max(0.08);
        tf.scale = Vec3::splat(s);
    }
}

fn update_audio_engine(
    time: Res<Time>,
    audio: Res<Audio>,
    mut audio_instances: ResMut<Assets<AudioInstance>>,
    mut handles: ResMut<SoundHandles>,
    mut hands: ResMut<HandsState>,
    sim: Res<EngineSimState>,
    atmos: Res<super::atmos_weather::AtmosControlState>,
    hinges: Query<&HingePart>,
) {
    if !handles.loaded {
        return;
    }

    // Start persistent loops once.
    if handles.engine_idle_instance.is_none() {
        let h = audio
            .play(handles.engine_idle_loop.clone())
            .looped()
            .with_volume(-60.0)
            .handle();
        handles.engine_idle_instance = Some(h);
    }
    if handles.engine_load_instance.is_none() {
        let h = audio
            .play(handles.engine_load_loop.clone())
            .looped()
            .with_volume(-60.0)
            .handle();
        handles.engine_load_instance = Some(h);
    }
    if handles.starter_instance.is_none() {
        let h = audio
            .play(handles.starter_loop.clone())
            .looped()
            .with_volume(-60.0)
            .handle();
        handles.starter_instance = Some(h);
    }
    if handles.rain_instance.is_none() {
        let h = audio
            .play(handles.rain_loop.clone())
            .looped()
            .with_volume(-60.0)
            .handle();
        handles.rain_instance = Some(h);
    }

    // Drain queued mechanic one-shot SFX immediately for zero latency!
    while let Some(sfx) = hands.pending_sfx.pop_front() {
        let (clip, vol) = match sfx {
            MechanicSfx::RatchetClick => (&handles.ratchet, -8.0),
            MechanicSfx::MetalDrop => (&handles.metal_drop, -9.0),
            MechanicSfx::DoorSlam => (&handles.door_slam, -6.5),
            MechanicSfx::PourGlug | MechanicSfx::DripPlink => (&handles.pour_glug, -11.0),
            MechanicSfx::SwitchClick
            | MechanicSfx::JackPump
            | MechanicSfx::BackpackZip
            | MechanicSfx::WipeRag => (&handles.switch_click, -10.0),
            MechanicSfx::ErrorBuzz => (&handles.error_buzz, -13.0),
            MechanicSfx::GearGrind => (&handles.gear_grind, -8.0),
            MechanicSfx::TireHiss => (&handles.air_hiss, -10.0),
            MechanicSfx::TireThump => (&handles.tire_thump, -8.0),
        };
        audio.play(clip.clone()).with_volume(vol);
    }

    // Throttle continuous Kira tween commands to ~20 Hz (50ms) with smooth linear tweening
    // so pitch/volume crossfade silently with zero zipper noise or ring-buffer spam!
    handles.update_accum += time.delta_secs();
    if handles.update_accum < 0.05 {
        return;
    }
    handles.update_accum = 0.0;
    let tween = AudioTween::linear(Duration::from_millis(75));

    let mut open_factor = 0.0_f32;
    for h in &hinges {
        if matches!(h.kind, HingeKind::DoorFL | HingeKind::DoorFR | HingeKind::EngineDoghouse) {
            open_factor = open_factor.max(h.progress);
        }
    }
    // Slight realistic muffling inside closed cab vs louder with doghouse/door open.
    let base_gain_db = if sim.driving_mode {
        -10.0 + open_factor * 5.0
    } else {
        -6.5 + open_factor * 3.5
    };

    let (want_idle_db, want_idle_rate, want_load_db, want_load_rate) = if sim.running {
        let rpm_norm = ((sim.rpm - 720.0) / 3600.0).clamp(0.0, 1.0);
        // Load layer crossfades up smoothly with RPM + throttle pedal!
        let load_mix = (rpm_norm * 0.72 + sim.throttle * 0.68).clamp(0.0, 1.0);
        let idle_mix = (1.0 - load_mix * 0.72).clamp(0.22, 1.0);
        let idle_db = base_gain_db + 20.0 * idle_mix.log10();
        let load_db = base_gain_db + 2.0 + 20.0 * load_mix.max(0.002).log10();
        // Loop 1 recorded @ 840 RPM; Loop 2 recorded @ 1680 RPM!
        let idle_rate = (sim.rpm / 840.0).clamp(0.62, 2.35) as f64;
        let load_rate = (sim.rpm / 1680.0).clamp(0.48, 2.65) as f64;
        (idle_db.max(-60.0), idle_rate, load_db.max(-60.0), load_rate)
    } else {
        (-60.0, 1.0, -60.0, 1.0)
    };

    if let Some(ref h) = handles.engine_idle_instance
        && let Some(mut inst) = audio_instances.get_mut(h)
    {
        if (want_idle_db - handles.last_idle_db).abs() > 0.15 {
            inst.set_decibels(want_idle_db, tween.clone());
            handles.last_idle_db = want_idle_db;
        }
        inst.set_playback_rate(want_idle_rate, tween.clone());
    }
    if let Some(ref h) = handles.engine_load_instance
        && let Some(mut inst) = audio_instances.get_mut(h)
    {
        if (want_load_db - handles.last_load_db).abs() > 0.15 {
            inst.set_decibels(want_load_db, tween.clone());
            handles.last_load_db = want_load_db;
        }
        inst.set_playback_rate(want_load_rate, tween.clone());
    }

    let want_starter_db = if sim.starter_cranking { -9.0 } else { -60.0 };
    if (want_starter_db - handles.last_starter_db).abs() > 0.2
        && let Some(ref h) = handles.starter_instance
        && let Some(mut inst) = audio_instances.get_mut(h)
    {
        inst.set_decibels(want_starter_db, tween.clone());
        handles.last_starter_db = want_starter_db;
    }

    let want_rain_db = if atmos.preset == super::atmos_weather::WeatherPreset::Rain {
        -16.0
    } else {
        -60.0
    };
    if (want_rain_db - handles.last_rain_db).abs() > 0.2
        && let Some(ref h) = handles.rain_instance
        && let Some(mut inst) = audio_instances.get_mut(h)
    {
        inst.set_decibels(want_rain_db, tween);
        handles.last_rain_db = want_rain_db;
    }
}
