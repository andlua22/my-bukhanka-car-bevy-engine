# VW Golf Mk4 (1J, 2002) 1.6L 16V AZD — Official ETKA Reference (`catcar.info`)

Source catalog: `catcar.info` → VW → `Golf/Variant/4Motion Europe` → `2002` (Epis `266`, `RDW`).
Screenshots saved in [`references/`](file:///home/andlua/golf4-azd-bevy/references/):
- [`etka_10300_block_sump.png`](file:///home/andlua/golf4-azd-bevy/references/etka_10300_block_sump.png) — Cylinder block, lower cradle, oil sump & drain plug
- [`etka_10335_head_cover.png`](file:///home/andlua/golf4-azd-bevy/references/etka_10335_head_cover.png) — Cylinder head, integrated cam carrier, oil filler pipe
- [`etka_11507_oil_dipstick.png`](file:///home/andlua/golf4-azd-bevy/references/etka_11507_oil_dipstick.png) — Oil pump, oil filter, dipstick tube & dipstick
- [`etka_12905_airbox.png`](file:///home/andlua/golf4-azd-bevy/references/etka_12905_airbox.png) — Engine cover with integrated airbox & VW emblem
- [`etka_13311_intake_throttle.png`](file:///home/andlua/golf4-azd-bevy/references/etka_13311_intake_throttle.png) — Intake manifold, DBW throttle body, MAP, EGR valve & pipe
- [`etka_12122_cooling.png`](file:///home/andlua/golf4-azd-bevy/references/etka_12122_cooling.png) — Water pump, coolant pipe & G12 hoses

## MainGroup 1 — Engine (`AZD` / `BCB` 1.6L 16V 77 kW)

| ETKA Group | OEM Part Number | Description (AZD) | Fastener Spec | Bevy Asset Object |
|---|---|---|---|---|
| `10300` | `036103101AG` / `AT` | Cylinder block with pistons (`AZD`) | `N 10263801` M10×65 (×10) | `Part_Block_CylinderBlock` |
| `10300` | `030103601QA` / `603Q` | Engine oil sump (w/ level sensor option) | `N 90500601` M6×22 (×20), drain `N 90813201` M14×1.5 | `Part_Block_OilPan` |
| `10335` | `036103351M` | Cylinder head (16V DOHC aluminum) | `036103384E` M9×1.25×97 spline (×10) | `Part_AZD_CylinderHead` |
| `10335` | `036103383AB` | Metal multi-layer head gasket | — | `Part_Block_HeadGasket` |
| `10335` | `036103473K` | Integrated cam-carrier / cylinder head cover | `N 10247503` M6×65 (×11), `N 10300803` M6×45 (×4) | `Part_AZD_CamCarrierCover` |
| `10335` | `036115302G` | Oil filler pipe (AZD) | — | `Part_AZD_CamCarrierCover` |
| `10335` / `12905` | `036103940L` | VW emblem (blue/white, top cover) | — | `Part_InEx_EngineCoverAirbox` |
| `10950` | `036109119Q` | Main toothed timing belt (Z=130) | — | `Part_AZD_TimingBelt_Main` |
| `10950` | `036109119P` | Secondary cam-to-cam coupling belt (Z=58) | — | `Part_AZD_TimingBelt_Secondary` |
| `10950` | `036109121Q` | Upper toothed belt guard (was `036109121G`) | `N 01021810` M6×25 (×3) | `Part_AZD_TimingCover_Upper` |
| `10950` | `036109127S` | Lower toothed belt guard | `N 90215602` M8×35 (×2) | `Part_AZD_TimingCover_Lower` |
| `10950` | `036109243AC` / `AB` | Timing belt tensioner rollers | `N 10268302` M8×45 | `Part_AZD_TimingTensioner` |
| `10950` | `036109244D` | Idler pulley (+ bracket `036109181A`) | `N 90596906` M10×55×32 | `Part_AZD_TimingTensioner` |
| `11507` | `036115105D` | Oil pump | `N 0902612` M6×20 (×9) | `Part_Block_OilPump` |
| `11507` | `030115561AB` | Spin-on oil filter | — | `Part_Block_OilFilter` |
| `11507` | `036115629J` | Oil dipstick guide tube (AZD) | — | `Part_Block_Dipstick` |
| `11507` | `036115611M` | Oil dipstick (AZD) | — | `Part_Block_Dipstick` |
| `12122` | `036121008G` | Coolant / water pump (`AZD, BCB`) | `N 90215602` M8×35 (×2) | `Part_AZD_WaterPump` |
| `12122` | `032121065D` | Coolant distribution pipe | — | `Part_AZD_ThermostatHousing` |
| `12170` | `032121111` | Coolant regulator / thermostat housing | M6 bolts | `Part_AZD_ThermostatHousing` |
| `12905` | `036129607BE` / `CN` | Top engine cover w/ integrated airbox | `036129689B` rubber stop buffers | `Part_InEx_EngineCoverAirbox` |
| `12905` | `1J0129618` | Cold-air intake snorkel duct (airbox → televisor) | — | `Part_InEx_ColdAirSnorkel` |
| `12905` | `036198620` | Air filter element | — | (internal consumable) |
| `13311` | `036129711DE` / `FA` | Rear plastic intake manifold (`AZD, BCB`) | `N 90405002` M8×38 (×6) | `Part_InEx_IntakeManifold` |
| `13311` | `036133062M` | Electronic DBW throttle body (`AZD, BCB`) | `N 10080202` M6×50 (×4) | `Part_InEx_ThrottleBody` |
| `13311` | `036906051` | Manifold absolute pressure (MAP) sensor | `N 0139671` ST4.2×19 (×2) | `Part_InEx_MAPSensor` |
| `13311` | `036131503R` | EGR valve (`AZD, BCB`) | M6 bolts | `Part_InEx_EGRValve` |

## Key Chassis, Cooling & Electrical OEM Codes (`MainGroup 2, 8, 9`)

| Subsystem | OEM Part Number | Description | Bevy Asset Object |
|---|---|---|---|
| Cooling Reservoir | `1J0121403B` | Spherical G12 coolant expansion tank + blue cap | `Part_Golf4_Unibody` (bay detail) |
| Front Lock Carrier | `1J0805588T` | Front radiator core support ("televisor") | `Part_Golf4_Unibody` (bay detail) |
| Battery Fuse Box | `1J0937617D` | Battery-top fuse holder box | `Part_Wiring_BatteryFuseBox` |
| Pencil Coils (×4) | `036905715` | Individual pencil ignition coils (no distributor!) | `Part_AZD_IgnitionCoil_1..4` |
| Engine ECU | `036906034` | Magneti Marelli `4MV` ECU (cowl rain tray) | `Part_Wiring_ECU_4MV` |
| Fasteners (Body) | `N 10323901` / `WHT000868` | M6/M8 rivets, weld studs, cap nuts (`80010`) | `Socket_Bolt_*` (`chassis_golf4.glb`) |
