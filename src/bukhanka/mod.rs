pub mod assets;
pub mod audio;
pub mod axle_visuals;
pub mod body_metrics;
pub mod bolts;
pub mod atmos_weather;
pub mod body_layout;
pub mod body_lift;
pub mod cab_controls;
pub mod cargo;
pub mod detach;
pub mod drivetrain;
pub mod engine_heat;
pub mod engine_sim;
pub mod environment;
pub mod flexible_wiring;
pub mod fluids;
pub mod hands;
pub mod i18n;
pub mod impact_audio;
pub mod input;
pub mod gearbox_sim;
pub mod inventory;
pub mod jacks;
pub mod loc_keys;
pub mod messages;
pub mod mud;
pub mod climate;
pub mod orders;
pub mod panic_log;
pub mod particles;
pub mod part_spec;
pub mod player;
pub mod player_character;
pub mod save;
pub mod settings;
pub mod shelf_items;
pub mod storage;
pub mod socket_behaviour;
pub mod state;
pub mod surface;
pub mod suspension_physics;
pub mod tire_physics;
pub mod tyre_audio;
pub mod ui;
pub mod vehicle_mass;
pub mod belt_audio;
pub mod wear;
pub mod wheels;
pub mod wrench;

use avian3d::prelude::*;
use bevy::prelude::*;
use bevy_kira_audio::prelude::*;

/// Core plugin assembling the full UAZ-452 "Bukhanka" real-life mechanic & 4x4 simulator.
pub struct BukhankaGamePlugin;

impl Plugin for BukhankaGamePlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(Time::<Fixed>::from_hz(60.0))
            .init_resource::<i18n::Loc>()
            .init_resource::<drivetrain::DrivetrainState>()
            .add_plugins((
                // Avian's own measure of body sizes is far too slow for the van: `body_metrics`.
                PhysicsPlugins::default().build().disable::<BodySizeMetricsPlugin<Collider>>(),
                body_metrics::BodyMetricsPlugin,
                AudioPlugin,
                atmos_weather::AtmosWeatherPlugin,
                assets::BukhankaAssetPlugin,
                environment::EnvironmentPlugin,
                surface::SurfacePlugin,
                fluids::FluidSystemPlugin,
                inventory::PhysicalInventoryPlugin,
                cab_controls::CabControlsPlugin,
                gearbox_sim::GearboxSimPlugin,
                orders::OrdersPlugin,
            ))
            .add_plugins((
                (vehicle_mass::VehicleMassPlugin, body_lift::BodyLiftPlugin),
                tire_physics::TirePhysicsPlugin,
                suspension_physics::SuspensionPhysicsPlugin,
                engine_sim::EngineSimPlugin,
                flexible_wiring::FlexibleWiringPlugin,
                audio::FxAudioPlugin,
                (particles::ParticleFxPlugin, mud::MudPlugin),
                impact_audio::ImpactAudioPlugin,
                tyre_audio::TyreAudioPlugin,
                belt_audio::BeltAudioPlugin,
                shelf_items::ShopPlugin,
                player::FirstPersonPlayerPlugin,
                player_character::PlayerCharacterPlugin,
                socket_behaviour::SocketBehaviourPlugin,
                (ui::GameUiPlugin, state::AppStatePlugin, settings::SettingsPlugin, save::SavePlugin, input::ActionsPlugin),
            ));
    }
}
