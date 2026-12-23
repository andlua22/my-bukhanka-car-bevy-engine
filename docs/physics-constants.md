# Physics constants

Every constant Phase 3 added or retuned. The code is the source; this says why each value is what it
is.

## Wheels and tyres

| Constant | Value | Where | Why |
|---|---|---|---|
| Rolling resistance coefficient | 0.014 × ground × (1 + 2.2 × flatness) | `drivetrain.rs` | Unchanged in value. It now acts as a torque on the wheel, so it has an effect for the first time |
| Mud drag, per wheel | 150 N | `drivetrain.rs` | New. The plan's 260 N was one term for the whole van; this is per wheel in mud |
| Rolling resistance ceiling, per wheel | 1,400 N | `drivetrain.rs` | |
| Free wheel drag | 0.6 N·m·s/rad | `drivetrain.rs` | A wheel in the air runs down, to 1/e in about 4.3 s |
| Standstill hold | 40,000 N/m, below 0.3 m/s | `drivetrain.rs` | New. The slip model only grips against motion, so a parked van crept: 1.537 m in 10 s on 12 %, 3 mm now |
| Foot brake / handbrake | 2,600 N·m each wheel / 2,200 N·m rear | `suspension_physics.rs` | Unchanged; both now work with nobody driving |
| Bare rim radius and grip | 0.2205 m, × 0.45 | `wheels.rs` | |
| Brake drum radius and friction | 0.160 m, μ 0.5 | `suspension_physics.rs` | A hub with no wheel. Replaces a separate 95,000 N/m drum spring |
| Flat tyre sink | 0.085 m at 0 bar | `tire_physics.rs` | The mesh and the physics use the same figure (the mesh lost 0.032 m before) |
| Flattened part, bulge | lower 0.30, width + 0.14 | `tire_physics.rs` | |
| Steering pull of a flat | 0.24 rad at 8 m/s and over, rear at 0.45 of that | `tire_physics.rs` | Size unchanged, sign corrected |

## Jacks

| Constant | Value | Where |
|---|---|---|
| Jacking point height in the van's frame | 0.34 m | `jacks.rs` |
| One pump takes | 0.3 s | `jacks.rs` |
| The van slides off at | 0.30 m sideways | `jacks.rs` |
| A jack reaches a jacking point up to | 0.9 m above its foot | `jacks.rs` |
| The saddle holds sideways only with the handbrake on and ground up to | 6° | `jacks.rs` |
| Preload, full from 0.05 m of lift | 5,200 N | `jacks.rs` |
| Sideways hold | 16,000 N·s/m, at most 0.6 × lift force | `jacks.rs` |
| Stiffness and damping, bottle jacks | 72,000 N/m, 7,600 N·s/m | `jacks.rs` |
| Stiffness and damping, trolley jack | 95,000 N/m, 9,800 N·s/m | `jacks.rs` |
| Lift, per pump, force: bottle 2T | 0.28 m, 0.07 m, 24 kN | `inventory.rs` |
| Lift, per pump, force: bottle 5T | 0.38 m, 0.075 m, 38 kN | `inventory.rs` |
| Lift, per pump, force: trolley | 0.46 m, 0.09 m, 48 kN | `inventory.rs` |

A stood jack is a fixed body, tilted with the ground.

## Measured in the running game

`cargo run --example qa_tyres -- docs/qa/3`, van of 2,220 kg with the firewood order. "Before" is the
same probe on commit `6b3f729`. The probe stands the jacks and sets their height itself; it does
not click or press G. One run each, and runs differ (braking 7.1–7.6 m, the pull 3.8–4.2 m); screenshots are in `docs/qa/3/`.

| What | Before | After |
|---|---|---|
| Flat front-left (−X), coasting 1.5 s from 8 m/s, hands off | 4.13 m toward +X | 3.85 m toward −X |
| Sound tyres, same coast: speed left | 6.85 m/s | 6.73 m/s |
| Flat front-left: that corner drops | 0.072 m | 0.072 m |
| Parked on the ridge 10 s, handbrake on, seat empty | rolled 19.8 m | 0.00 m |
| Front-left wheel pulled, no jack: corner drops | 0.053 m, drum off the ground | 0.171 m, on the drum |
| Braking from 40 km/h on the pad, Winter tyres | 7.4 m | 7.1 m |
| Into the mud from z 13 in 4WD low | stalled at z 27.5 | z 30.1 in 4.4 s |

Rise of the jacking point at full pump, m (asked 0.28 / 0.38 / 0.46):

| Ground | Before | After |
|---|---|---|
| Flat | 0.225 / 0.311 / 0.394 | 0.225 / 0.310 / 0.410 |
| Mud dip | 0.254 / 0.350 / 0.434 (aimed at world zero) | 0.225 / 0.313 / 0.413 |
| Ridge | not comparable: the van was creeping and moved 0.23–0.64 m | 0.236 / 0.345 / 0.453 |

With the handbrake off on the ridge, a rear wheel jacked, the van rolls off and away (15 m in 5 s).

With a rear tyre punctured by a road hazard the van stalled at z 25.4, climbing out of the mud.

## Braking and coast-down, headless (`tests/tires_tests.rs`)

1,900 kg, aero drag, no `LinearDamping`, compound 1.0: 300 N a wheel for 5 s takes 8 m/s to 5.12;
60–0 km/h at 2,600 N·m a wheel takes 18.9 m on asphalt, 58.3 m on packed snow, 170.7 m on ice;
0–40 km/h takes 4.8 s.
