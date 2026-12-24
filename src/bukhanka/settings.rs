//! What the player sets on the settings panel, the file it is kept in, and the one place that hands
//! it to the game. The sound volumes are handed over in `audio`, the mouse is read in `player`.

use std::ffi::OsString;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;
use std::{env, fs};

use bevy::anti_alias::taa::TemporalAntiAliasing;
use bevy::app::OnAppExitSystems;
use bevy::light::{DirectionalLightShadowMap, FogVolume, PointLightShadowMap};
use bevy::prelude::*;
use bevy::render::camera::{MipBias, TemporalJitter};
use bevy::window::{MonitorSelection, PresentMode, PrimaryWindow, WindowMode};
use bevy_atmos::{AtmosLevel, AtmosSettings, LookSet, knobs};
use serde::{Deserialize, Serialize};

use super::atmos_weather::{
    AtmosControlState, WeatherPreset, apply_weather_preset, restore_look, set_contact_shadows, set_fog,
    set_hour, sync_controls_to_atmos,
};
use super::environment::{LAMP_SHADOW_PX, SUN_SHADOW_PX, ShopLampLight};
use super::i18n::{Lang, Loc};
use super::input::Bindings;
use super::player::{LookCaptureState, PlayerCamera};
use super::state::{PlayState, SkipMainMenu};

/// Degrees the field of view may be set to.
pub const FOV_RANGE: (f32, f32) = (60.0, 100.0);
/// Mouse speed as a share of the built-in one.
pub const SENSITIVITY_RANGE: (f32, f32) = (0.2, 3.0);
const FILE_NAME: &str = "settings.ron";
/// How long nothing may change before the file is written, so that a slider being dragged is not
/// written at every step.
const WRITE_AFTER: Duration = Duration::from_millis(500);
/// How long after a write that failed the next one is tried.
const RETRY_AFTER: Duration = Duration::from_secs(5);

/// Loudness of the whole and of each channel, 0..1.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Volumes {
    pub master: f32,
    pub engine: f32,
    pub effects: f32,
    pub ambient: f32,
    pub interface: f32,
}

impl Default for Volumes {
    fn default() -> Self {
        Self { master: 1.0, engine: 1.0, effects: 1.0, ambient: 1.0, interface: 1.0 }
    }
}

#[derive(Resource, Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GameSettings {
    pub language: Lang,
    /// `None`: as the look has it, until the player says otherwise.
    pub ssao: Option<bool>,
    pub taa: bool,
    /// `None`: as the look has it.
    pub fog: Option<bool>,
    pub shadows: bool,
    /// A cheaper picture: no shafts of light in the air, smaller shadow maps and fewer of them for
    /// the sun, rougher clouds, no occlusion.
    pub low_graphics: bool,
    /// The occlusion was asked for again while the lower graphics was chosen.
    pub low_ssao: bool,
    /// Borderless over the monitor the window is on; otherwise a window.
    pub fullscreen: bool,
    /// Frames wait for the screen.
    pub vsync: bool,
    pub fov_deg: f32,
    pub volume: Volumes,
    pub mouse_sensitivity: f32,
    pub invert_y: bool,
    /// The keys, mouse buttons and pad buttons of the actions.
    pub bindings: Bindings,
    /// The time of day and the weather last chosen. `None` leaves the look's own.
    pub hour: Option<f32>,
    pub weather: Option<WeatherPreset>,
    /// How often each of the two was chosen: the same one chosen again is to be done again.
    #[serde(skip)]
    pub picks: [u32; 2],
}

impl Default for GameSettings {
    fn default() -> Self {
        Self {
            language: Lang::default(),
            ssao: None,
            taa: true,
            fog: None,
            shadows: true,
            low_graphics: false,
            low_ssao: false,
            fullscreen: false,
            vsync: true,
            fov_deg: LookCaptureState::default().base_fov_deg,
            volume: Volumes::default(),
            mouse_sensitivity: 1.0,
            invert_y: false,
            bindings: Bindings::default(),
            hour: None,
            weather: None,
            picks: [0; 2],
        }
    }
}

impl GameSettings {
    /// The occlusion's own choice (`ssao`) is not touched: it is what there is again when the lower
    /// graphics goes.
    pub fn set_low_graphics(&mut self, on: bool) {
        self.low_graphics = on;
        self.low_ssao = false;
    }

    /// The player's word on the occlusion, which holds under the lower graphics too.
    pub fn choose_ssao(&mut self, on: bool) {
        self.ssao = Some(on);
        self.low_ssao = on && self.low_graphics;
    }

    pub fn choose_hour(&mut self, hour: f32) {
        self.hour = Some(hour);
        self.picks[0] += 1;
    }

    pub fn choose_weather(&mut self, preset: WeatherPreset) {
        self.weather = Some(preset);
        self.picks[1] += 1;
        // The foggy morning brings its own hour.
        if preset == WeatherPreset::FoggyMorning {
            self.hour = None;
        }
    }

    /// Gives up the chosen time and weather: the saved look's own are in force again.
    pub fn follow_the_look(&mut self) {
        (self.hour, self.weather) = (None, None);
    }

    pub fn follows_the_look(&self) -> bool {
        self.hour.is_none() && self.weather.is_none()
    }

    /// What a file says, with what it leaves out at its default and what is out of range brought in.
    pub fn from_ron(text: &str) -> Result<Self, ron::error::SpannedError> {
        ron::from_str(text).map(Self::in_range)
    }

    pub fn to_ron(&self) -> String {
        // Plain numbers, names and switches: there is nothing here that cannot be written.
        ron::ser::to_string_pretty(self, ron::ser::PrettyConfig::default()).expect("settings as RON")
    }

    fn in_range(mut self) -> Self {
        let usual = Self::default();
        let within = |value: f32, (low, high): (f32, f32), usual: f32| {
            if value.is_finite() { value.clamp(low, high) } else { usual }
        };
        self.fov_deg = within(self.fov_deg, FOV_RANGE, usual.fov_deg);
        self.mouse_sensitivity = within(self.mouse_sensitivity, SENSITIVITY_RANGE, usual.mouse_sensitivity);
        let v = &mut self.volume;
        for volume in [&mut v.master, &mut v.engine, &mut v.effects, &mut v.ambient, &mut v.interface] {
            *volume = within(*volume, (0.0, 1.0), 1.0);
        }
        self.hour = self.hour.filter(|hour| hour.is_finite()).map(|hour| hour.rem_euclid(24.0));
        self
    }
}

/// The game's own folder for what it keeps, from the values of the three environment variables.
pub fn data_dir(xdg: Option<OsString>, home: Option<OsString>, appdata: Option<OsString>) -> Option<PathBuf> {
    // A relative path in any of them is to be ignored.
    let absolute = |value: Option<OsString>| value.map(PathBuf::from).filter(|p| p.is_absolute());
    if cfg!(windows) {
        return absolute(appdata).map(|dir| dir.join("Bukhanka"));
    }
    absolute(xdg)
        .or_else(|| absolute(home).map(|dir| dir.join(".local/share")))
        .map(|dir| dir.join("bukhanka"))
}

/// Where the settings are kept, if anywhere.
#[derive(Resource, Debug, Clone)]
pub struct SettingsFile(pub Option<PathBuf>);

impl Default for SettingsFile {
    fn default() -> Self {
        let var = |name| env::var_os(name);
        Self(data_dir(var("XDG_DATA_HOME"), var("HOME"), var("APPDATA")).map(|dir| dir.join(FILE_NAME)))
    }
}

/// What was last read or written, and when the next look at it is due.
#[derive(Resource, Default)]
struct Stored {
    text: String,
    due: Option<Duration>,
}

/// Reads the settings at start and writes them after a change.
pub struct SettingsFilePlugin;

impl Plugin for SettingsFilePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<GameSettings>()
            .init_resource::<SettingsFile>()
            .init_resource::<Stored>()
            .add_systems(PreStartup, load)
            // Closing the window says `AppExit` in `Last` itself: this has to come after that.
            .add_systems(Last, save.in_set(OnAppExitSystems));
    }
}

/// A probe reads nobody's settings and writes none. A file that cannot be understood gives the
/// defaults, and stays as it is until the player changes something.
fn load(
    skip: Option<Res<SkipMainMenu>>,
    mut file: ResMut<SettingsFile>,
    mut settings: ResMut<GameSettings>,
    mut stored: ResMut<Stored>,
) {
    if skip.is_some() {
        file.0 = None;
    }
    if let Some(path) = &file.0 {
        match fs::read_to_string(path) {
            Ok(text) => match GameSettings::from_ron(&text) {
                Ok(read) => {
                    info!("settings: read {}", path.display());
                    *settings = read;
                }
                Err(error) => warn!("settings: {} is not understood: {error}", path.display()),
            },
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => warn!("settings: cannot read {}: {error}", path.display()),
        }
    }
    stored.text = settings.to_ron();
}

/// Writes once the changes have stopped for a moment. When the game is closing, whatever the file
/// does not hold is written at once, what an earlier write failed to as well.
fn save(
    time: Res<Time<Real>>,
    settings: Res<GameSettings>,
    file: Res<SettingsFile>,
    mut stored: ResMut<Stored>,
    mut exit: MessageReader<AppExit>,
) {
    if settings.is_changed() {
        stored.due = Some(time.elapsed() + WRITE_AFTER);
    }
    let leaving = exit.read().count() > 0;
    if !(leaving || stored.due.is_some_and(|due| time.elapsed() >= due)) {
        return;
    }
    stored.due = None;
    let Some(path) = &file.0 else { return };
    let text = settings.to_ron();
    if text == stored.text {
        return;
    }
    match write_whole(path, &text) {
        Ok(()) => {
            info!("settings: wrote {}", path.display());
            stored.text = text;
        }
        Err(error) => {
            warn!("settings: cannot write {}: {error}", path.display());
            stored.due = Some(time.elapsed() + RETRY_AFTER);
        }
    }
}

/// By another name first, so that a crash part way leaves the old file.
fn write_whole(path: &Path, text: &str) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let part = path.with_extension("ron.tmp");
    let mut file = fs::File::create(&part)?;
    file.write_all(text.as_bytes())?;
    file.sync_all()?;
    drop(file);
    fs::rename(part, path)
}

pub struct SettingsPlugin;

impl Plugin for SettingsPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(SettingsFilePlugin)
            .init_resource::<LowHold>()
            .init_resource::<LookEditor>()
            // After the atmosphere has its knobs, and again where the F9 editor may have turned them.
            .add_systems(PostStartup, read_look)
            .add_systems(OnEnter(PlayState::Overlay), (read_look, follow_the_editor).chain())
            .add_systems(
                Update,
                (apply.before(sync_controls_to_atmos), show_window).run_if(resource_changed::<GameSettings>),
            )
            // Every frame: a look loaded would otherwise undo it. Before the editor's own turn too, so
            // that what it saves is never what is held.
            .add_systems(PreUpdate, hold_low_graphics)
            .add_systems(Update, hold_low_graphics.after(apply).after(sync_controls_to_atmos).before(LookSet))
            // After the atmosphere has brought its volume to the camera.
            .add_systems(Last, put_shafts_away);
    }
}

/// Gives the window its mode and its wait for the screen. Only what differs from the last time, so
/// that at the defaults a window is left as whoever opened it set it up. No exclusive fullscreen:
/// on Wayland it does nothing.
pub fn show_window(
    settings: Res<GameSettings>,
    mut handed: Local<Option<(bool, bool)>>,
    mut windows: Query<&mut Window, With<PrimaryWindow>>,
) {
    let Ok(mut window) = windows.single_mut() else { return };
    let now = (settings.fullscreen, settings.vsync);
    let usual = GameSettings::default();
    let was = handed.replace(now).unwrap_or((usual.fullscreen, usual.vsync));
    if now.0 != was.0 {
        window.mode = if now.0 {
            WindowMode::BorderlessFullscreen(MonitorSelection::Current)
        } else {
            WindowMode::Windowed
        };
    }
    if now.1 != was.1 {
        window.present_mode = if now.1 { PresentMode::Fifo } else { PresentMode::AutoNoVsync };
    }
}

/// Whether the F9 editor is open. While it is, the look is shown and saved as it is, without what
/// the lower graphics holds down.
#[derive(Resource, Clone, Copy)]
pub struct LookEditor(pub fn() -> bool);

impl Default for LookEditor {
    fn default() -> Self {
        Self(bevy_atmos::editor::open)
    }
}

/// What the lower graphics holds down, each knob and the most it may be.
const LOW_KNOBS: [(&str, f32); 3] = [("clouds.quality", 1.0), ("shadows.cascades", 2.0), (SSAO, 0.0)];
const SSAO: &str = "ssao.enabled";

/// For each of `LOW_KNOBS` that is held, what the look had before, `None` inside for a knob that was
/// unset.
#[derive(Resource, Default)]
struct LowHold([Option<Option<f32>>; LOW_KNOBS.len()]);

impl LowHold {
    fn slot(&mut self, name: &str) -> Option<&mut Option<f32>> {
        let at = LOW_KNOBS.iter().position(|(knob, _)| *knob == name)?;
        self.0[at].as_mut()
    }

    /// What the look has at `name`, held or not.
    fn look(&mut self, name: &str, default: f32) -> f32 {
        match self.slot(name) {
            Some(was) => was.unwrap_or(default),
            None => knobs::get(name, default),
        }
    }

    /// Turns the look's own `name`: under a hold, what will be there when it goes.
    fn set_look(&mut self, name: &str, value: f32) {
        match self.slot(name) {
            Some(was) => *was = Some(value),
            None => knobs::set(name, Some(value)),
        }
    }
}

/// Holds the knobs of `LOW_KNOBS` and the size of the shadow maps down while the lower graphics is
/// chosen, and puts back what was there when it no longer is, or while the look is being edited.
/// What someone else has since put there stays.
fn hold_low_graphics(
    settings: Res<GameSettings>,
    editor: Res<LookEditor>,
    mut held: ResMut<LowHold>,
    sun_maps: Option<ResMut<DirectionalLightShadowMap>>,
    lamp_maps: Option<ResMut<PointLightShadowMap>>,
) {
    let low = settings.low_graphics;
    let hold = low && !(editor.0)();
    if hold || held.0.iter().any(Option::is_some) {
        // Not through `knobs::get`: the editor's comparison makes it answer with the defaults.
        let look = knobs::all();
        for ((name, most), held) in LOW_KNOBS.into_iter().zip(held.0.iter_mut()) {
            let now = look.get(name).copied();
            if !hold || (name == SSAO && settings.low_ssao) {
                if let Some(was) = held.take()
                    && now == Some(most)
                {
                    knobs::set(name, was);
                }
            } else if now.is_none_or(|v| v > most) {
                *held = Some(now);
                knobs::set(name, Some(most));
            } else if now != Some(most) {
                *held = None;
            }
        }
    }
    let smaller = |usual: usize| if low { usual / 2 } else { usual };
    if let Some(mut maps) = sun_maps
        && maps.size != smaller(SUN_SHADOW_PX)
    {
        maps.size = smaller(SUN_SHADOW_PX);
    }
    if let Some(mut maps) = lamp_maps
        && maps.size != smaller(LAMP_SHADOW_PX)
    {
        maps.size = smaller(LAMP_SHADOW_PX);
    }
}

/// Where the volume of the shafts is put: so far off that no pixel looks into it.
const OUT_OF_SIGHT: Vec3 = Vec3::new(0.0, -1.0e5, 0.0);

/// The lower graphics has no shafts of light. How strong they are is the look's and the weather's to
/// say, and they keep saying it: it is the volume the atmosphere keeps round the camera that is put
/// where nothing sees it. The atmosphere brings it back every frame it is not.
fn put_shafts_away(
    settings: Res<GameSettings>,
    editor: Res<LookEditor>,
    mut volumes: Query<&mut GlobalTransform, With<FogVolume>>,
) {
    if !settings.low_graphics || (editor.0)() {
        return;
    }
    for mut at in &mut volumes {
        *at = GlobalTransform::from_translation(OUT_OF_SIGHT);
    }
}

/// Takes from the look what it has on and how its clock runs, so that the panel shows it and a
/// weather chosen later does not undo it.
fn read_look(mut atmos: ResMut<AtmosControlState>, mut held: ResMut<LowHold>) {
    atmos.ssao_enabled = held.look(SSAO, 1.0) > 0.5;
    atmos.fog_enabled = knobs::get("fog.distance", 0.0) > 0.0 || knobs::get("shafts.strength", 0.0) > 0.0;
    atmos.time_speed = knobs::get("time.speed", atmos.time_speed);
    // Unset once the clock has got where it was sent.
    if knobs::is_set("time.hour") {
        atmos.hour = knobs::get("time.hour", atmos.hour);
    }
}

/// What the editor has since turned the other way is no longer held over the look.
fn follow_the_editor(mut settings: ResMut<GameSettings>, atmos: Res<AtmosControlState>) {
    if settings.ssao.is_some_and(|on| on != atmos.ssao_enabled) {
        settings.ssao = None;
    }
    if settings.low_ssao && !atmos.ssao_enabled {
        settings.low_ssao = false;
    }
    if settings.fog.is_some_and(|on| on != atmos.fog_enabled) {
        settings.fog = None;
    }
}

/// A garage lamp whose shadows the settings have switched off.
#[derive(Component)]
struct ShadowsHeld;

/// The time and weather last handed over.
type Handed = (Option<f32>, Option<WeatherPreset>, [u32; 2]);

/// Turns only what differs from the settings, so that a look is left alone until the player asks
/// for something else.
#[allow(clippy::too_many_arguments)]
fn apply(
    mut commands: Commands,
    settings: Res<GameSettings>,
    mut handed: Local<Option<Handed>>,
    mut loc: ResMut<Loc>,
    mut atmos: ResMut<AtmosControlState>,
    mut capture: ResMut<LookCaptureState>,
    camera: Query<(Entity, Has<TemporalAntiAliasing>), With<PlayerCamera>>,
    mut lamps: Query<(Entity, &mut SpotLight, Has<ShadowsHeld>), With<ShopLampLight>>,
    looks: Option<Res<AtmosSettings>>,
    level: Option<Res<AtmosLevel>>,
    mut held: ResMut<LowHold>,
) {
    if loc.lang != settings.language {
        loc.lang = settings.language;
    }
    if capture.base_fov_deg != settings.fov_deg {
        capture.base_fov_deg = settings.fov_deg;
    }
    if let Some(on) = settings.ssao
        && on != (held.look(SSAO, 1.0) > 0.5)
    {
        held.set_look(SSAO, f32::from(u8::from(on)));
        atmos.ssao_enabled = on;
    }
    if let Some(on) = settings.fog
        && on != atmos.fog_enabled
    {
        set_fog(&mut atmos, on);
    }
    for (camera, has_taa) in &camera {
        if settings.taa && !has_taa {
            commands.entity(camera).insert(TemporalAntiAliasing::default());
        } else if !settings.taa && has_taa {
            // The jitter and the sharper mips it brought would stay behind without it.
            commands.entity(camera).remove::<(TemporalAntiAliasing, TemporalJitter, MipBias)>();
        }
    }
    if settings.shadows != atmos.shadows_enabled {
        atmos.shadows_enabled = settings.shadows;
        set_contact_shadows(&mut atmos, settings.shadows);
        for (lamp, mut light, held) in &mut lamps {
            if !settings.shadows && light.shadow_maps_enabled {
                light.shadow_maps_enabled = false;
                commands.entity(lamp).insert(ShadowsHeld);
            } else if settings.shadows && held {
                light.shadow_maps_enabled = true;
                commands.entity(lamp).remove::<ShadowsHeld>();
            }
        }
    }
    // Once when chosen, not held: the clock runs on. After the fog, so that a weather's own fog is
    // not mistaken for the one to give back; the weather before the hour, which has the last word.
    let now = (settings.hour, settings.weather, settings.picks);
    let last = handed.replace(now);
    // Given up: the look's own come back at once, not only at the next start.
    if settings.follows_the_look() && last.is_some_and(|(hour, weather, _)| hour.is_some() || weather.is_some()) {
        let saved = looks.zip(level).and_then(|(looks, level)| knobs::read(&looks, &level.0));
        restore_look(&mut atmos, &saved.unwrap_or_default(), settings.fog);
    }
    if let Some(preset) = settings.weather
        && last.is_none_or(|(_, weather, picks)| (weather, picks[1]) != (now.1, now.2[1]))
    {
        apply_weather_preset(&mut atmos, preset);
    }
    if let Some(hour) = settings.hour
        && last.is_none_or(|(at, _, picks)| (at, picks[0]) != (now.0, now.2[0]))
    {
        set_hour(&mut atmos, hour);
    }
}
