//! What every `Part_*` of the van weighs, is made of and takes to carry. Positions are not listed:
//! a part is weighed where its mesh is.

use super::inventory::ItemSizeClass;

/// What a part belongs to, for sums such as "the engine".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MassGroup {
    Engine,
    Cooling,
    Gearbox,
    Driveline,
    Chassis,
    Wheels,
    Body,
    Electrical,
}

/// What something sounds like when it lands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImpactMaterial {
    Steel,
    Rubber,
    Plastic,
    Glass,
    Fabric,
    Wood,
}

#[derive(Debug, Clone, Copy)]
pub struct PartSpec {
    pub name: &'static str,
    pub group: MassGroup,
    pub mass_kg: f32,
    pub material: ImpactMaterial,
    pub carry: ItemSizeClass,
}

/// Under 2 kg goes in a pocket, under 10 kg is carried in one hand.
pub const fn carry_class(mass_kg: f32) -> ItemSizeClass {
    if mass_kg < 2.0 {
        ItemSizeClass::Small
    } else if mass_kg < 10.0 {
        ItemSizeClass::Medium
    } else {
        ItemSizeClass::Heavy
    }
}

const fn spec(name: &'static str, group: MassGroup, mass_kg: f32, material: ImpactMaterial) -> PartSpec {
    PartSpec { name, group, mass_kg, material, carry: carry_class(mass_kg) }
}

pub fn part_spec(name: &str) -> Option<&'static PartSpec> {
    PART_SPECS.iter().find(|s| s.name == name)
}

/// The part's mass; a part nobody listed counts as 1 kg.
pub fn part_mass_kg(name: &str) -> f32 {
    part_spec(name).map_or(1.0, |s| s.mass_kg)
}

use ImpactMaterial::*;
use MassGroup::*;

/// Design masses in kg. `Part_Body_MainShell` is the balance: with it the full van with default
/// fluids weighs 1,900 kg.
#[rustfmt::skip]
pub const PART_SPECS: &[PartSpec] = &[
    // Engine, steel.
    spec("Part_UMZ417_Block", Engine, 56.0, Steel),
    spec("Part_UMZ417_CylinderHead", Engine, 22.0, Steel),
    spec("Part_UMZ417_Crankshaft", Engine, 17.0, Steel),
    spec("Part_UMZ417_Flywheel", Engine, 13.0, Steel),
    spec("Part_UMZ417_IntakeExhaustManifold", Engine, 10.0, Steel),
    spec("Part_UMZ417_Starter", Engine, 6.5, Steel),
    spec("Part_UMZ417_Alternator", Engine, 5.0, Steel),
    spec("Part_UMZ417_OilPan", Engine, 4.5, Steel),
    spec("Part_UMZ417_WaterPump", Engine, 3.2, Steel),
    spec("Part_UMZ417_Carburetor_K151", Engine, 3.0, Steel),
    spec("Part_UMZ417_RockerShaft", Engine, 2.6, Steel),
    spec("Part_UMZ417_ValveCover", Engine, 1.8, Steel),
    spec("Part_UMZ417_OilFilterHousing", Engine, 1.6, Steel),
    spec("Part_UMZ417_Distributor", Engine, 1.4, Steel),
    spec("Part_UMZ417_CoolingFan", Engine, 1.2, Steel),
    spec("Part_UMZ417_AirFilter_Base", Engine, 1.1, Steel),
    spec("Part_UMZ417_IgnitionCoil", Engine, 0.9, Steel),
    spec("Part_UMZ417_FuelPump_Mech", Engine, 0.8, Steel),
    spec("Part_UMZ417_OilFilter_Cartridge", Engine, 0.6, Steel),
    spec("Part_UMZ417_AirFilter_Lid", Engine, 0.5, Steel),
    spec("Part_UMZ417_HeadGasket", Engine, 0.3, Steel),
    spec("Part_UMZ417_Dipstick", Engine, 0.08, Steel),
    spec("Part_UMZ417_DrainPlug", Engine, 0.05, Steel),
    spec("Part_UMZ417_AirFilter_Wingnut", Engine, 0.03, Steel),
    spec("Part_UMZ417_ConRod_1", Engine, 0.9, Steel),
    spec("Part_UMZ417_ConRod_2", Engine, 0.9, Steel),
    spec("Part_UMZ417_ConRod_3", Engine, 0.9, Steel),
    spec("Part_UMZ417_ConRod_4", Engine, 0.9, Steel),
    spec("Part_UMZ417_Piston_1", Engine, 0.55, Steel),
    spec("Part_UMZ417_Piston_2", Engine, 0.55, Steel),
    spec("Part_UMZ417_Piston_3", Engine, 0.55, Steel),
    spec("Part_UMZ417_Piston_4", Engine, 0.55, Steel),
    spec("Part_UMZ417_SparkPlug_1", Engine, 0.07, Steel),
    spec("Part_UMZ417_SparkPlug_2", Engine, 0.07, Steel),
    spec("Part_UMZ417_SparkPlug_3", Engine, 0.07, Steel),
    spec("Part_UMZ417_SparkPlug_4", Engine, 0.07, Steel),
    // Engine, fabric.
    spec("Part_UMZ417_AirFilter_Element", Engine, 0.4, Fabric),
    // Engine, plastic.
    spec("Part_UMZ417_DistributorCap", Engine, 0.25, Plastic),
    spec("Part_UMZ417_FuelFilter", Engine, 0.1, Plastic),
    spec("Part_UMZ417_DistributorRotor", Engine, 0.05, Plastic),
    // Engine, rubber.
    spec("Part_UMZ417_V_Belt", Engine, 0.15, Rubber),
    // Cooling, steel.
    spec("Part_UMZ417_Radiator", Cooling, 11.0, Steel),
    // Cooling, rubber.
    spec("Part_UMZ417_RadiatorHose_Lower", Cooling, 0.6, Rubber),
    spec("Part_UMZ417_RadiatorHose_Upper", Cooling, 0.6, Rubber),
    // Electrical, glass.
    spec("Part_UMZ417_HeadlightBulb_L", Electrical, 0.1, Glass),
    spec("Part_UMZ417_HeadlightBulb_R", Electrical, 0.1, Glass),
    // Gearbox, steel.
    spec("Part_Drive_Gearbox_4Spd", Gearbox, 14.0, Steel),
    spec("Part_Drive_CounterShaft", Gearbox, 3.6, Steel),
    spec("Part_Drive_OutputShaft", Gearbox, 2.4, Steel),
    spec("Part_Drive_InputShaft", Gearbox, 1.9, Steel),
    spec("Part_Drive_Gearbox_TopCover", Gearbox, 1.6, Steel),
    spec("Part_Drive_Gear_1st", Gearbox, 1.5, Steel),
    spec("Part_Drive_Gear_2nd", Gearbox, 1.2, Steel),
    spec("Part_Drive_Gear_3rd", Gearbox, 1.0, Steel),
    spec("Part_Drive_Gear_4th", Gearbox, 0.9, Steel),
    spec("Part_Drive_Gear_Reverse", Gearbox, 0.9, Steel),
    spec("Part_Drive_Gearbox_FrontRetainer", Gearbox, 0.9, Steel),
    spec("Part_Drive_Synchro_1_2", Gearbox, 0.7, Steel),
    spec("Part_Drive_Synchro_3_4", Gearbox, 0.7, Steel),
    spec("Part_Drive_Bearing_Front", Gearbox, 0.5, Steel),
    spec("Part_Drive_Bearing_Rear", Gearbox, 0.5, Steel),
    // Driveline, steel.
    spec("Part_Drive_TransferCase_RK", Driveline, 28.0, Steel),
    spec("Part_Drive_Bellhousing", Driveline, 11.0, Steel),
    spec("Part_Drive_RearDriveshaft", Driveline, 11.0, Steel),
    spec("Part_Drive_Muffler", Driveline, 9.5, Steel),
    spec("Part_Drive_FrontDriveshaft", Driveline, 9.0, Steel),
    spec("Part_Drive_ClutchPressurePlate", Driveline, 5.5, Steel),
    spec("Part_Drive_HandbrakeDrum", Driveline, 4.5, Steel),
    spec("Part_Drive_ExhaustDownpipe", Driveline, 4.0, Steel),
    spec("Part_Drive_Tailpipe", Driveline, 2.5, Steel),
    spec("Part_Drive_GearboxMount", Driveline, 2.2, Steel),
    spec("Part_Drive_ClutchDisc", Driveline, 1.2, Steel),
    spec("Part_Drive_ShiftLinkage", Driveline, 1.2, Steel),
    spec("Part_Drive_ClutchSlaveCylinder", Driveline, 0.9, Steel),
    spec("Part_Drive_GearLever", Driveline, 0.7, Steel),
    spec("Part_Drive_TransferLever_4WD", Driveline, 0.7, Steel),
    spec("Part_Drive_TransferLever_LowRange", Driveline, 0.7, Steel),
    spec("Part_Drive_ClutchFork", Driveline, 0.6, Steel),
    spec("Part_Drive_ThrowoutBearing", Driveline, 0.5, Steel),
    // Chassis, steel.
    spec("Part_Frame_Ladder", Chassis, 295.0, Steel),
    spec("Part_Axle_Front", Chassis, 82.0, Steel),
    spec("Part_Axle_Rear", Chassis, 78.0, Steel),
    spec("Part_Susp_LeafSpring_FL", Chassis, 14.0, Steel),
    spec("Part_Susp_LeafSpring_FR", Chassis, 14.0, Steel),
    spec("Part_Susp_LeafSpring_RL", Chassis, 15.0, Steel),
    spec("Part_Susp_LeafSpring_RR", Chassis, 15.0, Steel),
    spec("Part_Fuel_Tank_Left", Chassis, 16.0, Steel),
    spec("Part_Fuel_Tank_Right", Chassis, 16.0, Steel),
    spec("Part_Susp_SteeringBox", Chassis, 7.0, Steel),
    spec("Part_Frame_PintleHitch", Chassis, 4.5, Steel),
    spec("Part_Frame_Crossmember_3_Removable", Chassis, 4.0, Steel),
    spec("Part_Susp_TieRod", Chassis, 2.6, Steel),
    spec("Part_Susp_DragLink", Chassis, 1.8, Steel),
    spec("Part_Frame_TowHook_FL", Chassis, 1.0, Steel),
    spec("Part_Frame_TowHook_FR", Chassis, 1.0, Steel),
    spec("Part_Susp_Shock_FL", Chassis, 2.2, Steel),
    spec("Part_Susp_Shock_FR", Chassis, 2.2, Steel),
    spec("Part_Susp_Shock_RL", Chassis, 2.2, Steel),
    spec("Part_Susp_Shock_RR", Chassis, 2.2, Steel),
    // Wheels, steel.
    spec("Part_Wheel_Rim_FL", Wheels, 13.0, Steel),
    spec("Part_Wheel_Rim_FR", Wheels, 13.0, Steel),
    spec("Part_Wheel_Rim_RL", Wheels, 13.0, Steel),
    spec("Part_Wheel_Rim_RR", Wheels, 13.0, Steel),
    spec("Part_Wheel_Spare", Wheels, 13.0, Steel),
    // Wheels, rubber.
    spec("Part_Wheel_Tire_FL", Wheels, 15.0, Rubber),
    spec("Part_Wheel_Tire_FR", Wheels, 15.0, Rubber),
    spec("Part_Wheel_Tire_RL", Wheels, 15.0, Rubber),
    spec("Part_Wheel_Tire_RR", Wheels, 15.0, Rubber),
    spec("Part_Wheel_Tire_Spare", Wheels, 15.0, Rubber),
    // Body, steel.
    spec("Part_Body_MainShell", Body, 397.0, Steel),
    spec("Part_Body_CargoDoor_R", Body, 32.0, Steel),
    spec("Part_Body_Door_FL", Body, 24.0, Steel),
    spec("Part_Body_Door_FR", Body, 24.0, Steel),
    spec("Part_Body_Bumper_Front", Body, 24.0, Steel),
    spec("Part_Body_RearDoor_L", Body, 21.0, Steel),
    spec("Part_Body_RearDoor_R", Body, 21.0, Steel),
    spec("Part_Body_Bumper_Rear", Body, 20.0, Steel),
    spec("Part_Body_Dashboard", Body, 14.0, Steel),
    spec("Part_Body_EngineDoghouse", Body, 10.5, Steel),
    spec("Part_Body_RadiatorShroud", Body, 3.0, Steel),
    spec("Part_Body_SteeringColumn", Body, 3.0, Steel),
    spec("Part_Body_FrontGrille", Body, 1.5, Steel),
    spec("Part_Body_GloveboxLid", Body, 0.6, Steel),
    spec("Part_Body_GrabHandle", Body, 0.3, Steel),
    spec("Part_Body_FuelFlap_L", Body, 0.2, Steel),
    spec("Part_Body_FuelFlap_R", Body, 0.2, Steel),
    spec("Part_Body_Wiper_L", Body, 0.3, Steel),
    spec("Part_Body_Wiper_R", Body, 0.3, Steel),
    spec("Part_Doghouse_Latch_1", Body, 0.15, Steel),
    spec("Part_Doghouse_Latch_2", Body, 0.15, Steel),
    spec("Part_Doghouse_Latch_3", Body, 0.15, Steel),
    spec("Part_Doghouse_Latch_4", Body, 0.15, Steel),
    spec("Part_Pedal_Brake", Body, 0.8, Steel),
    spec("Part_Pedal_Clutch", Body, 0.8, Steel),
    spec("Part_Pedal_Gas", Body, 0.8, Steel),
    spec("Part_Lever_Handbrake", Body, 1.5, Steel),
    spec("Part_Lever_FuelTankSelector", Body, 0.3, Steel),
    spec("Part_Door_WindowCrank_L", Body, 0.2, Steel),
    spec("Part_Door_WindowCrank_R", Body, 0.2, Steel),
    // Body, fabric.
    spec("Part_Body_Seat_Driver", Body, 17.0, Fabric),
    spec("Part_Body_Seat_Passenger", Body, 17.0, Fabric),
    spec("Part_Body_Seat_RearBench_L", Body, 24.0, Fabric),
    spec("Part_Body_Seat_RearBench_R", Body, 24.0, Fabric),
    spec("Part_Body_SunVisor_L", Body, 0.4, Fabric),
    spec("Part_Body_SunVisor_R", Body, 0.4, Fabric),
    // Body, rubber.
    spec("Part_Body_FloorMat_L", Body, 2.0, Rubber),
    spec("Part_Body_FloorMat_R", Body, 2.0, Rubber),
    // Body, wood.
    spec("Part_Body_FoldingTable", Body, 3.0, Wood),
    // Body, glass.
    spec("Part_Body_Windshield", Body, 11.0, Glass),
    spec("Part_Body_SideGlass_L1", Body, 2.6, Glass),
    spec("Part_Body_SideGlass_L2", Body, 2.6, Glass),
    spec("Part_Body_SideGlass_L3", Body, 2.6, Glass),
    spec("Part_Body_SideGlass_L4", Body, 2.6, Glass),
    spec("Part_Body_SideGlass_R1", Body, 2.6, Glass),
    spec("Part_Body_SideGlass_R2", Body, 2.6, Glass),
    spec("Part_Body_SideGlass_R3", Body, 2.6, Glass),
    spec("Part_Door_Glass_FL", Body, 3.0, Glass),
    spec("Part_Door_Glass_FR", Body, 3.0, Glass),
    spec("Part_Body_Headlight_L", Body, 1.2, Glass),
    spec("Part_Body_Headlight_R", Body, 1.2, Glass),
    spec("Part_Body_RearViewMirror", Body, 0.3, Glass),
    // Body, plastic.
    spec("Part_Body_SteeringWheel", Body, 2.0, Plastic),
    spec("Part_Body_Mirror_L", Body, 1.2, Plastic),
    spec("Part_Body_Mirror_R", Body, 1.2, Plastic),
    spec("Part_Body_Plate_Front", Body, 0.25, Plastic),
    spec("Part_Body_Plate_Rear", Body, 0.25, Plastic),
    spec("Part_Body_Taillight_L", Body, 0.4, Plastic),
    spec("Part_Body_Taillight_R", Body, 0.4, Plastic),
    spec("Part_Body_TurnSignal_L", Body, 0.2, Plastic),
    spec("Part_Body_TurnSignal_R", Body, 0.2, Plastic),
    spec("Part_Lever_Choke", Body, 0.1, Plastic),
    spec("Part_Needle_Amp", Body, 0.1, Plastic),
    spec("Part_Needle_Fuel", Body, 0.1, Plastic),
    spec("Part_Needle_Oil", Body, 0.1, Plastic),
    spec("Part_Needle_Speed", Body, 0.1, Plastic),
    spec("Part_Needle_Temp", Body, 0.1, Plastic),
    spec("Part_Switch_CabinLight", Body, 0.1, Plastic),
    spec("Part_Switch_Headlights", Body, 0.1, Plastic),
    spec("Part_Switch_HeaterFan", Body, 0.1, Plastic),
    spec("Part_Switch_IgnitionKey", Body, 0.1, Plastic),
    spec("Part_Switch_Wipers", Body, 0.1, Plastic),
    // Electrical, plastic.
    spec("Part_Elec_Battery_12V", Electrical, 18.5, Plastic),
    spec("Part_Elec_FuseBox", Electrical, 0.8, Plastic),
    spec("Part_Elec_StarterRelay", Electrical, 0.4, Plastic),
    spec("Part_Elec_VoltageRegulator", Electrical, 0.6, Plastic),
    spec("Part_Elec_CabinLamp", Electrical, 0.3, Plastic),
    spec("Part_Elec_CabinLamp_Rear", Electrical, 0.3, Plastic),
];
