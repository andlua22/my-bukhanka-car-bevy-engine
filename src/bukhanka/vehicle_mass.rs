use avian3d::prelude::{AngularInertia, CenterOfMass, Mass};
use bevy::prelude::*;

use super::assets::{BukhankaRegistry, BukhankaRoot, DetachablePart};
use super::fluids::VehicleFluids;
use super::part_spec::{MassGroup, part_spec};

/// Live computed physical mass distribution of the UAZ-452 "Bukhanka" (`~1,850–1,950 kg` curb weight).
#[derive(Resource, Debug, Clone)]
pub struct VehicleMassReadout {
    pub total_mass_kg: f32,
    pub com_local: Vec3,
    pub engine_mass_kg: f32,
    pub fuel_l_kg: f32,
    pub fuel_r_kg: f32,
    pub dirty_timer: f32,
}

impl Default for VehicleMassReadout {
    fn default() -> Self {
        Self {
            total_mass_kg: 1880.0,
            com_local: Vec3::new(0.0, 0.88, 0.14),
            engine_mass_kg: 160.0,
            fuel_l_kg: 25.5,
            fuel_r_kg: 12.0,
            dirty_timer: 0.0,
        }
    }
}

/// Dynamically recomputes `Mass` and `CenterOfMass` on the `RigidBody::Dynamic` Bukhanka root
/// whenever detachable parts are installed/removed or fluid levels change (uneven L/R fuel shifts balance!).
pub struct VehicleMassPlugin;

impl Plugin for VehicleMassPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<VehicleMassReadout>()
            .add_systems(FixedUpdate, recompute_vehicle_mass_and_com);
    }
}

/// A lump of mass in the van's frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MassPoint {
    pub mass_kg: f32,
    pub at: Vec3,
}

impl MassPoint {
    pub const fn new(mass_kg: f32, at: Vec3) -> Self {
        Self { mass_kg, at }
    }
}

/// Brackets, wiring and fittings that are no part of their own; a stripped frame stays stable on it.
pub const BALLAST: MassPoint = MassPoint::new(75.0, Vec3::new(0.0, 0.90, 0.0));

/// Which fluids still have somewhere to be.
#[derive(Debug, Clone, Copy)]
pub struct FluidHomes {
    pub oil: bool,
    pub coolant: bool,
    pub fuel_left: bool,
    pub fuel_right: bool,
}

impl FluidHomes {
    pub const ALL: Self = Self { oil: true, coolant: true, fuel_left: true, fuel_right: true };
}

/// The fluids aboard: fuel left and right (uneven tanks shift the balance), oil, coolant.
pub fn fluid_points(fluids: &VehicleFluids, homes: FluidHomes) -> [MassPoint; 4] {
    let point = |present: bool, litres: f32, density: f32, at: Vec3| {
        MassPoint::new(if present { litres * density } else { 0.0 }, at)
    };
    [
        point(homes.fuel_left, fluids.fuel_left_liters, 0.75, Vec3::new(-0.72, 0.48, -0.17)),
        point(homes.fuel_right, fluids.fuel_right_liters, 0.75, Vec3::new(0.72, 0.48, -0.17)),
        point(homes.oil, fluids.oil_liters, 0.88, Vec3::new(0.0, 0.66, 1.05)),
        point(homes.coolant, fluids.coolant_liters, 1.06, Vec3::new(0.0, 0.92, 1.80)),
    ]
}

/// What the physics body is given.
#[derive(Debug, Clone, Copy)]
pub struct MassProps {
    pub total_kg: f32,
    pub com: Vec3,
    pub inertia: Vec3,
}

pub fn mass_properties(points: &[MassPoint]) -> MassProps {
    let sum: f32 = points.iter().map(|p| p.mass_kg).sum();
    let moment: Vec3 = points.iter().map(|p| p.at * p.mass_kg).sum();
    let total_kg = sum.clamp(450.0, 3200.0);
    // Keep CoM height realistic (slightly low for rock-solid roll stability while still leaning in corners!).
    let mut com = moment / total_kg;
    com.y = com.y.clamp(0.55, 1.12);

    // Rotational inertia about the live CoM: point-mass terms plus a body-shape floor so a
    // stripped van does not become a spinning top and a fully loaded one does not feel like a rock.
    let mut inertia = Vec3::ZERO;
    for p in points {
        let d = p.at - com;
        inertia.x += p.mass_kg * (d.y * d.y + d.z * d.z);
        inertia.y += p.mass_kg * (d.x * d.x + d.z * d.z);
        inertia.z += p.mass_kg * (d.x * d.x + d.y * d.y);
    }
    // Distributed body mass (shell, cargo, panels) contributes ~1.25x the point-mass estimate.
    inertia *= 1.25;
    let inertia = inertia.max(Vec3::new(820.0, 900.0, 320.0)).min(Vec3::splat(9_500.0));
    MassProps { total_kg, com, inertia }
}

fn recompute_vehicle_mass_and_com(
    time: Res<Time>,
    registry: Res<BukhankaRegistry>,
    fluids: Res<VehicleFluids>,
    parts_q: Query<&DetachablePart>,
    mut readout: ResMut<VehicleMassReadout>,
    mut root_q: Query<(&mut Mass, &mut CenterOfMass, &mut AngularInertia), With<BukhankaRoot>>,
) {
    readout.dirty_timer -= time.delta_secs();
    if readout.dirty_timer > 0.0 {
        return;
    }
    readout.dirty_timer = 0.25; // Recompute at 4 Hz (zero overhead, instant feel after engine/wheel removal!)

    let Some(root_ent) = registry.root else {
        return;
    };
    let Ok((mut mass, mut com, mut inertia)) = root_q.get_mut(root_ent) else {
        return;
    };

    let mut points = vec![BALLAST];
    let mut engine_kg = 0.0;
    for part in &parts_q {
        // A pane leaves the van with its door.
        let carried_off = part
            .mount_parent
            .is_some_and(|p| parts_q.get(p).is_ok_and(|parent| !parent.installed));
        if !part.installed || carried_off {
            continue;
        }
        let Some(spec) = part_spec(&part.name) else { continue };
        let at = registry
            .part_centers
            .get(&part.name)
            .copied()
            .unwrap_or(part.mount_local_tf.translation);
        points.push(MassPoint::new(spec.mass_kg, at));
        if spec.group == MassGroup::Engine {
            engine_kg += spec.mass_kg;
        }
    }
    let fluid = fluid_points(&fluids, FluidHomes::ALL);
    points.extend(fluid);
    let props = mass_properties(&points);

    if (mass.0 - props.total_kg).abs() > 0.25 {
        mass.0 = props.total_kg;
    }
    if (com.0 - props.com).length() > 0.002 {
        com.0 = props.com;
    }
    if (inertia.principal - props.inertia).length() > 1.0 {
        inertia.principal = props.inertia;
    }

    readout.total_mass_kg = props.total_kg;
    readout.com_local = props.com;
    readout.engine_mass_kg = engine_kg;
    readout.fuel_l_kg = fluid[0].mass_kg;
    readout.fuel_r_kg = fluid[1].mass_kg;
}
