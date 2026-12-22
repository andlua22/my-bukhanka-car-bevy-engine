use crate::car_loader::CarAssemblyRegistry;
use crate::mechanic::MechanicAction;
use crate::powertrain::PowertrainState;
use crate::winter::WinterWorldState;
use bevy::prelude::*;
use rodio::cpal::BufferSize;
use rodio::{Decoder, DeviceSinkBuilder, MixerDeviceSink, Player, Source};
use std::f32::consts::TAU;
use std::io::Cursor;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// Marker resource inserted in headless / QA / `--no-audio` runs so we never touch PipeWire/ALSA.
#[derive(Resource, Default)]
pub struct AudioDisabled;

/// Resilient PipeWire/ALSA-safe rodio audio engine:
/// - Lazy init after Vulkan shaders finish compiling (no startup XRUN)
/// - Large 8192-sample buffer with fallback to device default
/// - Silent error flag callback (prevents `ERROR rodio::stream: alsa::poll() returned POLLERR` spam)
/// - Automatic cooldown reconnect if PipeWire switches sinks or suspends
#[derive(Resource)]
pub struct ResilientAudioEngine {
    engine_wav: Arc<[u8]>,
    starter_wav: Arc<[u8]>,
    wrench_wav: Arc<[u8]>,
    sink: Option<MixerDeviceSink>,
    engine_player: Option<Player>,
    starter_player: Option<Player>,
    error_flag: Arc<AtomicBool>,
    retry_cooldown: f32,
    init_delay: f32,
    failed_attempts: u32,
}

impl Default for ResilientAudioEngine {
    fn default() -> Self {
        Self {
            engine_wav: Arc::from(generate_engine_loop_wav()),
            starter_wav: Arc::from(generate_starter_loop_wav()),
            wrench_wav: Arc::from(generate_wrench_click_wav()),
            sink: None,
            engine_player: None,
            starter_player: None,
            error_flag: Arc::new(AtomicBool::new(false)),
            retry_cooldown: 0.0,
            init_delay: 1.5,
            failed_attempts: 0,
        }
    }
}

impl ResilientAudioEngine {
    fn open_stream(&mut self) {
        self.error_flag.store(false, Ordering::Relaxed);
        let flag = Arc::clone(&self.error_flag);
        let err_cb = move |_err: rodio::cpal::StreamError| {
            flag.store(true, Ordering::Relaxed);
        };

        let sink_res = DeviceSinkBuilder::from_default_device()
            .and_then(|builder| {
                builder
                    .with_buffer_size(BufferSize::Fixed(8192))
                    .with_error_callback(err_cb.clone())
                    .open_stream()
            })
            .or_else(|_| {
                DeviceSinkBuilder::from_default_device().and_then(|builder| {
                    builder
                        .with_buffer_size(BufferSize::Default)
                        .with_error_callback(err_cb)
                        .open_sink_or_fallback()
                })
            });

        let Ok(mut sink) = sink_res else {
            self.failed_attempts = self.failed_attempts.saturating_add(1);
            self.retry_cooldown = (2.0 * self.failed_attempts as f32).min(15.0);
            if self.failed_attempts == 1 {
                warn!("Аудіопристрій тимчасово недоступний — повторимо підключення автоматично.");
            }
            return;
        };

        sink.log_on_drop(false);
        self.failed_attempts = 0;

        let engine_player = Player::connect_new(sink.mixer());
        engine_player.set_volume(0.0);
        if let Ok(dec) = Decoder::new(Cursor::new(self.engine_wav.clone())) {
            engine_player.append(dec.repeat_infinite());
        }

        let starter_player = Player::connect_new(sink.mixer());
        starter_player.set_volume(0.0);
        if let Ok(dec) = Decoder::new(Cursor::new(self.starter_wav.clone())) {
            starter_player.append(dec.repeat_infinite());
        }

        self.engine_player = Some(engine_player);
        self.starter_player = Some(starter_player);
        self.sink = Some(sink);
    }

    fn play_wrench_sfx(&self) {
        let Some(ref sink) = self.sink else {
            return;
        };
        if let Ok(dec) = Decoder::new(Cursor::new(self.wrench_wav.clone())) {
            let p = Player::connect_new(sink.mixer());
            p.set_volume(0.45);
            p.append(dec);
            p.detach();
        }
    }
}

/// Pure-Rust 16-bit mono PCM WAV builder (zero external files needed).
fn encode_wav_i16_mono(sample_rate: u32, samples: &[f32]) -> Vec<u8> {
    let data_len = (samples.len() * 2) as u32;
    let file_len = 36 + data_len;
    let mut out = Vec::with_capacity(44 + data_len as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&file_len.to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&sample_rate.to_le_bytes());
    out.extend_from_slice(&(sample_rate * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    for &s in samples {
        let clamped = s.clamp(-1.0, 1.0);
        out.extend_from_slice(&((clamped * 30000.0) as i16).to_le_bytes());
    }
    out
}

fn generate_engine_loop_wav() -> Vec<u8> {
    let sr = 22_050u32;
    let dur = 0.5;
    let n = (sr as f32 * dur) as usize;
    let f0 = 26.0; // Inline-4 16V AZD base firing fundamental (~780 rpm)
    let mut samples = Vec::with_capacity(n);
    for i in 0..n {
        let t = i as f32 / sr as f32;
        let phase = TAU * f0 * t;
        let h1 = 0.45 * phase.sin();
        let h2 = 0.30 * (2.0 * phase).sin();
        let h3 = 0.16 * (3.0 * phase + 0.4).sin();
        let h4 = 0.10 * (4.0 * phase).sin();
        let exhaust = 0.14 * (0.5 * phase).sin();
        samples.push(((h1 + h2 + h3 + h4 + exhaust) * 0.48).tanh());
    }
    encode_wav_i16_mono(sr, &samples)
}

fn generate_starter_loop_wav() -> Vec<u8> {
    let sr = 22_050u32;
    let dur = 0.35;
    let n = (sr as f32 * dur) as usize;
    let mut samples = Vec::with_capacity(n);
    for i in 0..n {
        let t = i as f32 / sr as f32;
        let chug = 0.5 + 0.5 * (TAU * 9.0 * t).sin();
        let whine = (TAU * 420.0 * t).sin() * 0.25 + (TAU * 84.0 * t).sin() * 0.45;
        samples.push(whine * (0.35 + 0.65 * chug) * 0.55);
    }
    encode_wav_i16_mono(sr, &samples)
}

fn generate_wrench_click_wav() -> Vec<u8> {
    let sr = 22_050u32;
    let dur = 0.085;
    let n = (sr as f32 * dur) as usize;
    let mut samples = Vec::with_capacity(n);
    for i in 0..n {
        let t = i as f32 / sr as f32;
        let env = (-t * 48.0).exp();
        let click1 = (TAU * 1850.0 * t).sin() * env;
        let click2 = if t > 0.025 {
            (TAU * 2320.0 * (t - 0.025)).sin() * (-(t - 0.025) * 60.0).exp() * 0.7
        } else {
            0.0
        };
        samples.push((click1 + click2) * 0.5);
    }
    encode_wav_i16_mono(sr, &samples)
}

pub fn update_engine_audio(
    time: Res<Time>,
    disabled: Option<Res<AudioDisabled>>,
    registry: Res<CarAssemblyRegistry>,
    pt: Res<PowertrainState>,
    winter: Res<WinterWorldState>,
    mut audio: ResMut<ResilientAudioEngine>,
) {
    if disabled.is_some() || !registry.loaded {
        return;
    }
    let dt = time.delta_secs().min(0.1);

    // Wait briefly after assets load so initial Vulkan pipeline compilation never starves PipeWire.
    if audio.init_delay > 0.0 {
        audio.init_delay -= dt;
        return;
    }

    // Detect backend stream errors (e.g. PipeWire sink switch / suspend) and reconnect cleanly.
    if audio.error_flag.swap(false, Ordering::Relaxed) {
        audio.engine_player = None;
        audio.starter_player = None;
        audio.sink = None;
        audio.retry_cooldown = 1.5;
    }

    if audio.sink.is_none() {
        if audio.retry_cooldown > 0.0 {
            audio.retry_cooldown -= dt;
            return;
        }
        if audio.failed_attempts < 5 {
            audio.open_stream();
        }
        return;
    }

    if let Some(ref player) = audio.engine_player {
        if pt.engine_running {
            let speed = (pt.rpm / 780.0).clamp(0.75, 7.2);
            let vol = (0.14 + pt.throttle * 0.22 + (pt.rpm / 6500.0) * 0.14).clamp(0.0, 0.52);
            player.set_speed(speed);
            player.set_volume(vol);
        } else {
            player.set_volume(0.0);
        }
    }

    if let Some(ref player) = audio.starter_player {
        if pt.starter_cranking {
            let cold_drag = if winter.ambient_temp_c < 0.0 { 0.88 } else { 1.0 };
            player.set_speed(cold_drag);
            player.set_volume(0.30);
        } else {
            player.set_volume(0.0);
        }
    }
}

pub fn play_wrench_sfx_listener(
    disabled: Option<Res<AudioDisabled>>,
    mut events: MessageReader<MechanicAction>,
    audio: Res<ResilientAudioEngine>,
) {
    if disabled.is_some() {
        for _ in events.read() {}
        return;
    }
    let mut should_play = false;
    for ev in events.read() {
        if matches!(ev, MechanicAction::PlayWrenchSfx) {
            should_play = true;
        }
    }
    if should_play {
        audio.play_wrench_sfx();
    }
}
