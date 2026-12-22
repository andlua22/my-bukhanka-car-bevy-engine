use avian3d::prelude::{AngularInertia, CenterOfMass, Mass};
use bevy::prelude::*;

use super::assets::{BukhankaRegistry, BukhankaRoot, DetachablePart};
use super::body_layout as layout;
use super::fluids::VehicleFluids;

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

/// Returns `(mass_kg, vehicle_local_pos)` for major UAZ-452 passport mass groups.
fn part_passport_mass(name: &str) -> (f32, Vec3) {
    match name {
        // Core chassis & body shell (matching real UAZ-452 ~1,880 kg curb weight).
        "Part_Frame_Ladder" => (295.0, Vec3::new(0.0, 0.62, 0.0)),
        "Part_Axle_Front" => (82.0, Vec3::new(0.0, 0.372, 1.15)),
        "Part_Axle_Rear" => (78.0, Vec3::new(0.0, 0.372, -1.15)),
        "Part_Body_MainShell" => (575.0, Vec3::new(0.0, 1.32, -0.05)),

        // UMZ-4178 engine assembly (~160 kg total sitting forward over the front axle!).
        "Part_UMZ417_Block" => (68.0, Vec3::new(0.0, 0.84, 1.05)),
        "Part_UMZ417_CylinderHead" => (26.0, Vec3::new(0.0, 1.06, 1.05)),
        "Part_UMZ417_Crankshaft" => (18.0, Vec3::new(0.0, 0.72, 1.05)),
        "Part_UMZ417_Flywheel" => (14.0, Vec3::new(0.0, 0.72, 0.72)),
        "Part_UMZ417_OilPan" => (6.0, Vec3::new(0.0, 0.62, 1.05)),
        "Part_UMZ417_IntakeExhaustManifold" => (11.0, Vec3::new(-0.22, 0.96, 1.05)),
        "Part_UMZ417_Carburetor_K151" => (3.5, Vec3::new(-0.18, 1.18, 1.05)),
        "Part_UMZ417_Radiator" => (11.0, Vec3::new(0.0, 0.92, 1.82)),
        "Part_UMZ417_Starter" => (6.5, Vec3::new(0.22, 0.68, 0.86)),
        "Part_UMZ417_Alternator" => (5.5, Vec3::new(0.24, 0.84, 1.32)),

        // Gearbox + transfer case (~68 kg mid-front).
        "Part_Drive_Gearbox_4Spd" => (34.0, Vec3::new(0.0, 0.68, 0.36)),
        "Part_Drive_TransferCase_RK" => (28.0, Vec3::new(0.0, 0.68, 0.08)),
        "Part_Drive_Bellhousing" => (11.0, Vec3::new(0.0, 0.70, 0.62)),
        "Part_Drive_FrontDriveshaft" => (9.0, Vec3::new(0.08, 0.42, 0.72)),
        "Part_Drive_RearDriveshaft" => (11.0, Vec3::new(0.06, 0.46, -0.52)),
        "Part_Drive_Muffler" => (9.5, Vec3::new(-0.30, 0.48, -0.25)),

        // Wheels (4 x 28 kg + 28 kg spare tucked under rear overhang).
        "Part_Wheel_Rim_FL" => (28.0, Vec3::new(-0.721, 0.372, 1.15)),
        "Part_Wheel_Rim_FR" => (28.0, Vec3::new(0.721, 0.372, 1.15)),
        "Part_Wheel_Rim_RL" => (28.0, Vec3::new(-0.721, 0.372, -1.15)),
        "Part_Wheel_Rim_RR" => (28.0, Vec3::new(0.721, 0.372, -1.15)),
        "Part_Wheel_Spare" => (28.0, Vec3::new(0.11, 0.37, -1.70)),

        // Doors and bumpers (used until the mesh bounds are known), seats, doghouse, battery, empty fuel tanks.
        "Part_Body_Door_FL" => (24.0, layout::DOOR_FL),
        "Part_Body_Door_FR" => (24.0, layout::DOOR_FR),
        "Part_Body_CargoDoor_R" => (32.0, layout::CARGO_DOOR_R),
        "Part_Body_RearDoor_L" => (21.0, layout::REAR_DOOR_L),
        "Part_Body_RearDoor_R" => (21.0, layout::REAR_DOOR_R),
        "Part_Body_Bumper_Front" => (24.0, layout::BUMPER_FRONT),
        "Part_Body_Bumper_Rear" => (20.0, layout::BUMPER_REAR),
        "Part_Door_Glass_FL" => (3.0, layout::DOOR_FL + Vec3::Y * 0.40),
        "Part_Door_Glass_FR" => (3.0, layout::DOOR_FR + Vec3::Y * 0.40),
        "Part_Body_FoldingTable" => (4.0, layout::blender(0.0, -0.40, 1.20)),
        "Part_Elec_CabinLamp_Rear" => (0.3, layout::blender(0.0, 1.20, 2.03)),
        "Part_Body_Seat_Driver" => (17.0, Vec3::new(0.636, 1.05, 1.18)),
        "Part_Body_Seat_Passenger" => (17.0, Vec3::new(-0.651, 1.05, 1.18)),
        "Part_Body_Seat_RearBench_L" => (24.0, Vec3::new(-0.664, 0.98, -1.22)),
        "Part_Body_Seat_RearBench_R" => (24.0, Vec3::new(0.664, 0.98, -1.22)),
        "Part_Body_EngineDoghouse" => (7.5, Vec3::new(-0.04, 1.07, 1.06)),
        "Part_Body_RadiatorShroud" => (3.0, Vec3::new(0.0, 0.96, 1.68)),
        "Part_Body_Dashboard" => (14.0, Vec3::new(0.0, 1.28, 1.68)),
        "Part_Elec_Battery_12V" => (18.5, Vec3::new(0.58, 0.86, 0.615)),
        "Part_Fuel_Tank_Left" => (16.0, Vec3::new(-0.72, 0.45, -0.17)),
        "Part_Fuel_Tank_Right" => (16.0, Vec3::new(0.72, 0.45, -0.17)),
        "Part_Susp_LeafSpring_FL" => (14.0, Vec3::new(-0.62, 0.46, 1.15)),
        "Part_Susp_LeafSpring_FR" => (14.0, Vec3::new(0.62, 0.46, 1.15)),
        "Part_Susp_LeafSpring_RL" => (15.0, Vec3::new(-0.62, 0.46, -1.15)),
        "Part_Susp_LeafSpring_RR" => (15.0, Vec3::new(0.62, 0.46, -1.15)),
        _ => (0.0, Vec3::ZERO),
    }
}

/// Doors, their panes and bumpers are weighed where their mesh is, so they follow the exported body.
fn weighed_at_mesh(name: &str) -> bool {
    [
        "Part_Body_Door_",
        "Part_Door_Glass_",
        "Part_Body_CargoDoor_",
        "Part_Body_RearDoor_",
        "Part_Body_Bumper_",
    ]
    .iter()
    .any(|p| name.starts_with(p))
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

    // Baseline unsprung/structural ballast so even stripped frame stays stable (~75 kg misc brackets/wiring/glass -> ~1,951 kg curb weight).
    let mut sum_m = 75.0_f32;
    let mut sum_mp = Vec3::new(0.0, 0.90, 0.0) * 75.0;
    let mut eng_m = 0.0_f32;
    // (mass, local position) pairs re-used for the inertia tensor once the CoM is known.
    let mut points: Vec<(f32, Vec3)> = vec![(75.0, Vec3::new(0.0, 0.90, 0.0))];

    for part in &parts_q {
        // A pane leaves the van with its door.
        let carried_off = part
            .mount_parent
            .is_some_and(|p| parts_q.get(p).is_ok_and(|parent| !parent.installed));
        if !part.installed || carried_off {
            continue;
        }
        let (pm, design_pos) = part_passport_mass(&part.name);
        let pos = registry
            .part_centers
            .get(&part.name)
            .copied()
            .filter(|_| weighed_at_mesh(&part.name))
            .unwrap_or(design_pos);
        if pm > 0.0 {
            sum_m += pm;
            sum_mp += pos * pm;
            points.push((pm, pos));
            if part.name.starts_with("Part_UMZ417_") {
                eng_m += pm;
            }
        }
    }

    // Add real fluid weights (uneven left/right fuel shifts lateral balance!).
    let fuel_l_kg = fluids.fuel_left_liters * 0.75;
    let fuel_r_kg = fluids.fuel_right_liters * 0.75;
    let oil_kg = fluids.oil_liters * 0.88;
    let cool_kg = fluids.coolant_liters * 1.06;

    sum_m += fuel_l_kg + fuel_r_kg + oil_kg + cool_kg;
    sum_mp += Vec3::new(-0.72, 0.48, -0.17) * fuel_l_kg;
    sum_mp += Vec3::new(0.72, 0.48, -0.17) * fuel_r_kg;
    sum_mp += Vec3::new(0.0, 0.66, 1.05) * oil_kg;
    sum_mp += Vec3::new(0.0, 0.92, 1.80) * cool_kg;
    points.push((fuel_l_kg, Vec3::new(-0.72, 0.48, -0.17)));
    points.push((fuel_r_kg, Vec3::new(0.72, 0.48, -0.17)));
    points.push((oil_kg, Vec3::new(0.0, 0.66, 1.05)));
    points.push((cool_kg, Vec3::new(0.0, 0.92, 1.80)));

    let final_m = sum_m.clamp(450.0, 3200.0);
    // Keep CoM height realistic (slightly low for rock-solid roll stability while still leaning in corners!).
    let mut final_com = sum_mp / final_m;
    final_com.y = final_com.y.clamp(0.55, 1.12);

    if (mass.0 - final_m).abs() > 0.25 {
        mass.0 = final_m;
    }
    if (com.0 - final_com).length() > 0.002 {
        com.0 = final_com;
    }

    // Rotational inertia about the live CoM: point-mass terms plus a body-shape floor so a
    // stripped van does not become a spinning top and a fully loaded one does not feel like a rock.
    let mut inertia_diag = Vec3::ZERO;
    for (m, pos) in &points {
        let d = *pos - final_com;
        inertia_diag.x += m * (d.y * d.y + d.z * d.z);
        inertia_diag.y += m * (d.x * d.x + d.z * d.z);
        inertia_diag.z += m * (d.x * d.x + d.y * d.y);
    }
    // Distributed body mass (shell, cargo, panels) contributes ~1.25x the point-mass estimate.
    inertia_diag *= 1.25;
    let floor = Vec3::new(820.0, 900.0, 320.0);
    let target_inertia = inertia_diag.max(floor).min(Vec3::splat(9_500.0));
    if (inertia.principal - target_inertia).length() > 1.0 {
        inertia.principal = target_inertia;
    }

    readout.total_mass_kg = final_m;
    readout.com_local = final_com;
    readout.engine_mass_kg = eng_m;
    readout.fuel_l_kg = fuel_l_kg;
    readout.fuel_r_kg = fuel_r_kg;
}
