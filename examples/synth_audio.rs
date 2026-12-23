//! Makes every sound of the game into `assets/audio`, where they are committed. The game only
//! loads them.
//!
//! `cargo run --example synth_audio`

use std::f32::consts::{PI, TAU};
use std::path::Path;

use my_golf_4_car::bukhanka::impact_audio::ImpactClip;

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

/// Removes DC offset, makes a loop seamless and normalizes the peak. With `loop_fade > 0` the
/// samples run that much past the end of the loop, and what runs past is faded into the start, so
/// that the wrap carries the signal on.
fn finalize_audio(samples: &mut Vec<f32>, loop_fade: usize, peak_target: f32) {
    if loop_fade > 0 {
        let len = samples.len() - loop_fade;
        for i in 0..loop_fade {
            let c = 0.5 - 0.5 * (i as f32 / loop_fade as f32 * PI).cos();
            samples[i] = samples[len + i] * (1.0 - c) + samples[i] * c;
        }
        samples.truncate(len);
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

fn write_wav_file(path: &Path, sample_rate: u32, samples: &[f32]) {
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
    std::fs::write(path, buf).expect("write a clip");
}

/// One struck sound: a few decaying partials and a burst of noise.
fn synthesize(clip: ImpactClip, sample_rate: f32) -> Vec<f32> {
    // Length, partials as (Hz, level, decay /s), and noise as (level, decay /s, low-pass 0..1).
    type Recipe = (f32, &'static [(f32, f32, f32)], (f32, f32, f32));
    let (seconds, partials, (noise, noise_decay, smooth)): Recipe = match clip {
        ImpactClip::ClangLight => (0.35, &[(1850.0, 1.0, 16.0), (2960.0, 0.6, 22.0), (4410.0, 0.35, 30.0)], (0.5, 120.0, 0.8)),
        ImpactClip::ClangHeavy => (0.60, &[(420.0, 1.0, 8.0), (790.0, 0.7, 10.0), (1330.0, 0.45, 15.0)], (0.7, 60.0, 0.5)),
        ImpactClip::Thud => (0.22, &[(78.0, 1.0, 22.0), (131.0, 0.5, 30.0)], (0.35, 45.0, 0.08)),
        ImpactClip::Clack => (0.14, &[(880.0, 0.7, 45.0), (1420.0, 0.5, 60.0)], (0.8, 80.0, 0.35)),
        ImpactClip::Glass => (0.45, &[(3150.0, 1.0, 12.0), (5220.0, 0.7, 16.0), (7040.0, 0.4, 22.0)], (0.3, 200.0, 1.0)),
        ImpactClip::Wood => (0.20, &[(240.0, 1.0, 28.0), (610.0, 0.5, 40.0)], (0.45, 90.0, 0.25)),
        ImpactClip::Fabric => (0.16, &[(95.0, 0.25, 35.0)], (1.0, 32.0, 0.05)),
    };
    let mut seed = 0x452A_u32.wrapping_add(clip as u32);
    let mut filtered = 0.0;
    let mut samples: Vec<f32> = (0..(seconds * sample_rate) as usize)
        .map(|i| {
            let t = i as f32 / sample_rate;
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let white = (seed >> 8) as f32 / (1u32 << 23) as f32 - 1.0;
            filtered += smooth * (white - filtered);
            let ring: f32 = partials.iter().map(|&(hz, level, decay)| (TAU * hz * t).sin() * level * (-t * decay).exp()).sum();
            // A millisecond of attack, so that the clip does not click.
            (ring + filtered * noise * (-t * noise_decay).exp()) * (t / 0.001).min(1.0)
        })
        .collect();
    finalize_audio(&mut samples, 0, 0.7);
    samples
}

/// Engine, starter, rain and the workshop sounds. They share one noise source, so their order fixes
/// their bytes.
fn workshop(dir: &Path) {
    let sr = 44_100u32;
    let srf = sr as f32;
    let mut rng = Rng32(0x452A_178B);

    // 1. UMZ-4178 2.4L OHV Inline-4 DEEP CHUNKY IDLE (4.0s @ 44.1 kHz, exact 112 firing cycles = 28 Hz / 840 RPM).
    let eng_len = (sr * 4) as usize;
    let mut eng = Vec::with_capacity(eng_len);
    // The noise the next clip starts from, as if this one had no run past its end.
    let mut after = 0;
    let mut lp1 = LowPass::new(260.0, srf);
    let mut lp2 = LowPass::new(420.0, srf);
    let mut intake_lp = LowPass::new(680.0, srf);
    let mut valve_lp = LowPass::new(1650.0, srf);
    let cyl_gain = [1.08_f32, 0.92, 1.03, 0.90];
    let cyl_jitter = [0.00_f32, 0.015, -0.010, 0.008];
    for i in 0..eng_len + (sr / 8) as usize {
        if i == eng_len {
            after = rng.0;
        }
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
    rng.0 = after;
    finalize_audio(&mut eng, (sr / 8) as usize, 0.78);
    write_wav_file(&dir.join("umz417_idle.wav"), sr, &eng);

    // 2. UMZ-4178 THROTTLE / LOAD GROWL (4.0s @ 44.1 kHz, exact 224 firing cycles = 56 Hz / 1680 RPM).
    let mut load = Vec::with_capacity(eng_len);
    let mut l_lp1 = LowPass::new(560.0, srf);
    let mut l_lp2 = LowPass::new(980.0, srf);
    let mut l_air = LowPass::new(1450.0, srf);
    let mut l_air_hp = 0.0_f32;
    for i in 0..eng_len + (sr / 8) as usize {
        if i == eng_len {
            after = rng.0;
        }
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
    rng.0 = after;
    finalize_audio(&mut load, (sr / 8) as usize, 0.80);
    write_wav_file(&dir.join("umz417_load.wav"), sr, &load);

    // 3. Heavy 12V Soviet Starter Cranking (2.0s seamless @ 44.1 kHz, exact 8 compression strokes = 240 RPM).
    let st_len = (sr * 2) as usize;
    let mut st = Vec::with_capacity(st_len);
    let mut st_lp = LowPass::new(520.0, srf);
    for i in 0..st_len + (sr / 10) as usize {
        if i == st_len {
            after = rng.0;
        }
        let t = i as f32 / srf;
        let stroke = (t * 4.0).fract();
        let lug = 0.26 + 0.74 * (1.0 - (-stroke * 10.0).exp()) * (-stroke * 2.8).exp();
        let pinion = (TAU * (196.0 + lug * 36.0) * t).sin() * 0.18
            + (TAU * (98.0 + lug * 18.0) * t).sin() * 0.42
            + (TAU * (294.0 + lug * 42.0) * t).sin() * 0.08;
        let chug = st_lp.process(rng.next_signed()) * lug * 0.42;
        st.push(((pinion * lug + chug) * 1.45).tanh());
    }
    rng.0 = after;
    finalize_audio(&mut st, (sr / 10) as usize, 0.72);
    write_wav_file(&dir.join("starter.wav"), sr, &st);

    // 4. Soft natural rain ambience (2.5s seamless @ 44.1 kHz).
    let rn_len = (sr as f32 * 2.5) as usize;
    let mut rn = Vec::with_capacity(rn_len);
    let mut rn_lp1 = LowPass::new(2800.0, srf);
    let mut rn_lp2 = LowPass::new(1400.0, srf);
    for i in 0..rn_len + (sr / 4) as usize {
        if i == rn_len {
            after = rng.0;
        }
        let raw = rng.next_signed();
        rn.push(rn_lp2.process(rn_lp1.process(raw)) * 0.9);
    }
    rng.0 = after;
    finalize_audio(&mut rn, (sr / 4) as usize, 0.42);
    write_wav_file(&dir.join("rain.wav"), sr, &rn);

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
    write_wav_file(&dir.join("ratchet.wav"), sr, &ratch);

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
    write_wav_file(&dir.join("metal_drop.wav"), sr, &cl);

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
    write_wav_file(&dir.join("door_slam.wav"), sr, &dr);

    // 8. Pour glug (0.24s).
    let mut gl = Vec::with_capacity((sr as f32 * 0.24) as usize);
    for i in 0..gl.capacity() {
        let t = i as f32 / srf;
        let env = (t * PI / 0.24).sin();
        let freq = 240.0 + (t / 0.24) * 320.0;
        gl.push((TAU * freq * t).sin() * env * 0.6);
    }
    finalize_audio(&mut gl, 0, 0.50);
    write_wav_file(&dir.join("pour_glug.wav"), sr, &gl);

    // 9. Crisp dashboard toggle click (0.06s).
    let mut sw = Vec::with_capacity((sr as f32 * 0.06) as usize);
    let mut sw_lp = LowPass::new(3200.0, srf);
    for i in 0..sw.capacity() {
        let t = i as f32 / srf;
        sw.push((sw_lp.process(rng.next_signed()) * 0.8 + (TAU * 1450.0 * t).sin() * 0.3) * (-t * 135.0).exp());
    }
    finalize_audio(&mut sw, 0, 0.55);
    write_wav_file(&dir.join("switch_click.wav"), sr, &sw);

    // 10. Soft low woody/buzz error cue (0.14s — not ear-piercing!).
    let mut bz = Vec::with_capacity((sr as f32 * 0.14) as usize);
    let mut bz_lp = LowPass::new(420.0, srf);
    for i in 0..bz.capacity() {
        let t = i as f32 / srf;
        let s = (TAU * 145.0 * t).sin() * 0.6 + (TAU * 218.0 * t).sin() * 0.3;
        bz.push(bz_lp.process(s) * (-t * 16.0).exp());
    }
    finalize_audio(&mut bz, 0, 0.45);
    write_wav_file(&dir.join("error_buzz.wav"), sr, &bz);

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
    write_wav_file(&dir.join("gear_grind.wav"), sr, &gr);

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
    write_wav_file(&dir.join("air_hiss.wav"), sr, &hs);

    // 13. Flat tire rubber thump (0.18s).
    let mut th = Vec::with_capacity((sr as f32 * 0.18) as usize);
    for i in 0..th.capacity() {
        let t = i as f32 / srf;
        let f = (72.0 - t * 165.0).max(32.0);
        th.push((TAU * f * t).sin() * (-t * 24.0).exp());
    }
    finalize_audio(&mut th, 0, 0.72);
    write_wav_file(&dir.join("tire_thump.wav"), sr, &th);
}

fn leak(dir: &Path) {
    let rate = 44_100_u32;
    let (mut seed, mut low, mut mean) = (0x2206_u32, 0.0_f32, 0.0_f32);
    let mut samples: Vec<f32> = (0..rate * 2 + rate / 10)
        .map(|i| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let white = (seed >> 8) as f32 / (1_u32 << 23) as f32 - 1.0;
            // A band between about 400 Hz and 4 kHz, with a slight flutter at the hole.
            low += 0.45 * (white - low);
            mean += 0.055 * (low - mean);
            (low - mean) * (0.92 + 0.08 * (i as f32 / rate as f32 * TAU * 11.0 + PI).sin())
        })
        .collect();
    finalize_audio(&mut samples, rate as usize / 10, 0.45);
    write_wav_file(&dir.join("tyre_leak.wav"), rate, &samples);
}

fn squeal(dir: &Path) {
    let rate = 44_100_u32;
    let mut samples: Vec<f32> = (0..rate)
        .map(|i| {
            let t = i as f32 / rate as f32;
            // Whole cycles over the second, so that the loop has no step in it.
            let warble = (t * TAU * 7.0).sin() * 3.0;
            let phase = t * TAU * 1250.0 + warble;
            phase.sin() * 0.7 + (phase * 2.0).sin() * 0.3
        })
        .collect();
    // No cross-fade: it would set the end of the loop against itself half a cycle out.
    finalize_audio(&mut samples, 0, 0.4);
    write_wav_file(&dir.join("belt_squeal.wav"), rate, &samples);
}

/// The top engine layer: 3200 rpm is 320 firings in three seconds, and the cross-fade is sixteen
/// whole firing periods, so the four cylinders stay in step over the wrap.
fn engine_high(dir: &Path) {
    let rate = 44_100_u32;
    let srf = rate as f32;
    let f0 = 320.0 / 3.0;
    let mut rng = Rng32(0x3200_0452);
    let (mut body, mut body2, mut air) = (LowPass::new(1100.0, srf), LowPass::new(1900.0, srf), LowPass::new(2600.0, srf));
    let mut air_hp = 0.0_f32;
    let gain = [1.06_f32, 0.93, 1.03, 0.95];
    let mut samples: Vec<f32> = (0..rate * 3 + 6615)
        .map(|i| {
            let t = i as f32 / srf;
            let firing = t * f0;
            let cylinder = (firing.floor() as usize) % 4;
            let fp = firing.fract();
            let pulse = (1.0 - (-fp * 22.0).exp()) * (-fp * 3.6).exp() * gain[cylinder];
            let bark: f32 = [(1.0, 0.34), (2.0, 0.40), (3.0, 0.30), (4.0, 0.22), (6.0, 0.14)]
                .iter()
                .map(|&(harmonic, level)| (TAU * f0 * harmonic * t).sin() * level)
                .sum();
            let low = air.process(rng.next_signed());
            let roar = low - air_hp;
            air_hp = air_hp * 0.90 + low * 0.10;
            let raw = bark * (0.50 + pulse * 0.90) + roar * (0.50 + pulse * 0.70) * 0.60;
            (body2.process(body.process(raw)) * 2.0).tanh()
        })
        .collect();
    finalize_audio(&mut samples, 6615, 0.80);
    write_wav_file(&dir.join("umz417_high.wav"), rate, &samples);
}

/// Straight-cut gears: whole frequencies over one second, so the loop has no step.
fn gear_whine(dir: &Path) {
    let rate = 44_100_u32;
    let mut samples: Vec<f32> = (0..rate)
        .map(|i| {
            let t = i as f32 / rate as f32;
            (TAU * 600.0 * t).sin() * 0.55 + (TAU * 612.0 * t).sin() * 0.30 + (TAU * 1200.0 * t).sin() * 0.20
        })
        .collect();
    finalize_audio(&mut samples, 0, 0.4);
    write_wav_file(&dir.join("gear_whine.wav"), rate, &samples);
}

/// Tyres rolling: two seconds of noise, coloured by the ground. `smooth` and `rough` are the
/// cut-offs of the band, `grain` how much single stones and clods stand out of it.
fn roll(dir: &Path, name: &str, seed: u32, rough: f32, smooth: f32, grain: f32) {
    let rate = 44_100_u32;
    let srf = rate as f32;
    let mut rng = Rng32(seed);
    let (mut top, mut bottom) = (LowPass::new(smooth, srf), LowPass::new(rough, srf));
    let mut knock = 0.0_f32;
    let mut samples: Vec<f32> = (0..rate * 2 + rate / 10)
        .map(|_| {
            let white = rng.next_signed();
            let low = top.process(white);
            if rng.next_signed() > 0.9985 {
                knock = 1.0;
            }
            knock *= 0.992;
            (low - bottom.process(low)) * (1.0 + knock * grain)
        })
        .collect();
    finalize_audio(&mut samples, rate as usize / 10, 0.45);
    write_wav_file(&dir.join(name), rate, &samples);
}

fn main() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/audio");
    std::fs::create_dir_all(&dir).expect("make assets/audio");
    workshop(&dir);
    for clip in ImpactClip::ALL {
        write_wav_file(&dir.join(clip.file()), 44_100, &synthesize(clip, 44_100.0));
    }
    leak(&dir);
    squeal(&dir);
    engine_high(&dir);
    gear_whine(&dir);
    roll(&dir, "roll_asphalt.wav", 0x0A51, 120.0, 2200.0, 0.3);
    roll(&dir, "roll_dirt.wav", 0x0D12, 80.0, 1400.0, 3.0);
    roll(&dir, "roll_mud.wav", 0x03D0, 40.0, 520.0, 1.6);
    roll(&dir, "roll_snow.wav", 0x0540, 300.0, 3600.0, 0.8);
}
