# PLAN.md: UAZ-452 "Bukhanka" master plan (Opus → Sonnet handoff)

---

## 1. Context

The owner asked for one plan covering phases 0A–0D (Blender) and 1–9 (Rust/Bevy) that Sonnet 5.6 can execute without guessing. The brief reads as if most of this is unbuilt. The 2026-12-22 audit found otherwise: `src/bukhanka/` holds 23 modules (about 17k lines) and already contains most systems. **This is a fix, finish and restructure plan, not a rebuild.**

How the audit was done: every module read, 13 GLBs parsed byte by byte, live Blender inspected read-only, vendored `bevy_atmos` diffed against upstream, and the main claims re-checked by separate reviewers. **The game was not launched and no cargo command was run.** Behaviour statements here come from code or geometry. Confirm each one in the running game before and after you fix it.

### Owner decisions (final)
| Topic | Decision |
|---|---|
| Layout | Move `src/bukhanka/` to `src/plugins/` |
| Safety | `git init` and a baseline commit first, then delete Golf 4 code and models in a second commit |
| Grille | **Match the references**: trapezoid opening, rounded upper corners, recessed, matte black mesh. This overrides "horizontal slats" in the brief |
| UI languages | Ukrainian (default) + English, one translation table, switch in Settings |

### Defaults chosen by the planner (owner may override)
- Body variant is the glazed bus (UAZ-2206), as in the blueprint. The photo shows a panel van.
- Target length is **4.440 m** (blueprint label). The model is already 4.448 m. Never rescale the body.
- One-piece windscreen: photo and blueprint both show one pane.
- Keep `Part_Body_Bumper_*`; delete the duplicate `Part_Frame_Bumper_*`.
- Keep `Part_Switch_IgnitionKey`; delete the duplicate `Part_Elec_IgnitionSwitch`, which is on the passenger side.
- A new game starts with the van assembled, on dry ground, with no snow.
- `orders.rs` and `climate.rs` stay. New consumables come from a garage shelf bought with `OrdersState.money_uah`.
- This plan supersedes `docs/plan-sonnet-physics-logic-ui.md`, which moves to `docs/archive/`.

---

## 2. Audit result in one page

| Phase | Exists now | Main gap |
|---|---|---|
| 0A Exterior | Recognisable body, correct overall size | Nose/windscreen 0.17–0.24 m too far forward, split windscreen, cargo door wrong size and place, no UVs, uncut floor |
| 0B Interior | Dash, 5 needles, switches, levers, pedals, doghouse, seats, benches | No numerals or gauge glass, no glovebox cavity, no movable door glass, no folding table |
| 0C Holes and parts | Nearly all parts separate | **None of the 356 non-U-bolt sockets has a real hole**; 50 of 171 parts cannot be targeted |
| 0D Tools | All listed tools modelled | Two jacks and all lamps lack UVs; origins need grip anchors |
| 1 World | Atmos port, SSAO/TAA/fog/AgX, garage, pit, yard | Clock frozen, normal maps ignored, terrain too coarse for ruts |
| 2 Physics | Dynamic chassis, live mass, raycast suspension | Drop colliders, one mass table, cargo bay, spring/shock animation |
| 3 Tires | TireState, slip model, punctures, 3 jacks | Pull inverted, rolling resistance cancels itself, jacks only work at y = 0 |
| 4 Cables, gearbox | 15 Verlet cables, wear, gear gating | Player cannot remove gearbox internals; condition never goes up |
| 5 Hands | Carry, backpack limits | Dropped doors and seat are lost; toolbox lid does not open |
| 6 Fluids | Oil, coolant, 2 tanks, puddles | Seizure rule, leak volumes, floating drain plug |
| 7 Player, cab, audio | Body rig, cab controls, 2-layer engine audio | Starter bypass, wipers and needles turn the wrong way, no low-pass or reverb |
| 8 UI | HUD, compass, 4 tabs | No main menu; a transparent overlay probably eats every menu click |
| 9 Save | Nothing | Everything |

### Top defects by leverage
| ID | Defect | Evidence (pre-migration path) | Fixed in |
|---|---|---|---|
| X1 | 17 of 18 `Col_*` nodes in `04_body_bukhanka.glb` repeat the parent transform, so pick volumes sit 1.2–2.5 m off | GLB bytes; `assets.rs:602-627` | R2, 0A |
| X2 | `vehicle_ready` counts 9 modules but tests `>= 6`; it can fire early or never (loading screen stays forever) | `assets.rs:476, 504, 585, 821` | R2 |
| X3 | Full-screen `Hud_FrostOverlay` has no `Pickable::IGNORE` and spawns above the menu | `ui.rs:1152` | R2 |
| X4 | 50 parts have no collider that resolves to them (gears, shafts, plugs, belt, block) | §9 list | R2, 0C |
| X5 | Air filter deadlock: wingnut can only be targeted as a bolt | `gearbox_sim.rs:173` | R2 |
| X6 | Dropped doors, doghouse, glovebox lid and driver seat can never be picked up | `player.rs:802, 945` | R2 |
| X7 | `cargo test` cannot compile (`tests/sim_tests.rs` imports removed modules) | `sim_tests.rs:4-12` | R0 |
| X8 | Floor of `Part_Body_MainShell` is one uncut slab through engine, gearbox, radiator and tyres | ray grid, 546 hits | 0A |
| X9 | `before(PhysicsSystems::First)` in `FixedUpdate` orders nothing (Avian runs in `FixedPostUpdate`) | `suspension_physics.rs:81` | R1 |

---

## 3. Crate & version compatibility matrix

Verified against `Cargo.toml`, `Cargo.lock`, `~/.cargo/registry` and the upstream clone.

| Crate | Locked | Needs Bevy | OK | Note |
|---|---|---|---|---|
| `bevy` | 0.20.1 | n/a | yes | `default-features = false`, features `3d, ui, png` |
| `avian3d` | 0.8.0 | 0.20 | yes | Runs in `FixedPostUpdate`, 6 substeps; parry3d 0.31.1 |
| `bevy-tnua` | 0.33.2 | 0.20 | yes | |
| `bevy-tnua-avian3d` | 0.13.2 | avian3d 0.8 | yes | |
| `bevy_kira_audio` | 0.27.1 | 0.20 | yes | Feature `wav`; kira 0.12.6; has `FilterBuilder`, `ReverbBuilder` |
| `bevy_atmos` **vendored** `crates/bevy_atmos` | 0.2.0 | 0.20.1 | **yes, use this** | Ported copy |
| `bevy_atmos` **upstream** `/home/andlua/ghclone/bevy_atmos` | 0.2.0 (a435d89) | **0.19.1** | **no** | Never point `Cargo.toml` here: it pulls a second Bevy |
| `glam` | 0.33.12 and 0.34.4 | n/a | yes | 0.34 is kira only. Never add `glam` directly; use `bevy::math` |
| `serde` | 1.0.230 (transitive) | n/a | add | R0: `serde = { version = "1", features = ["derive"] }` |
| `ron` | 0.12.3 (transitive) | n/a | add | R0: `ron = "0.12"` |
| `serde_json` | 1.0.157 (transitive) | n/a | add (dev) | R0: `[dev-dependencies] serde_json = "1"` for GLB contract tests |

**No other dependency is allowed** without the owner. No egui. No version bumps. rustc is 1.99.1, edition 2024.

**Shims already in the vendored `bevy_atmos`. Do not re-port:**
1. Eight shaders renamed `.wgsl` → `.wesl` (`ao_direct, cloud_layer, modern_water, rain, shelter, ssr, water, wet`); `clouds.wgsl` and `sky.wgsl` stay WGSL.
2. `#import x` → `import x;`, and `bevy_pbr::*` → `bevy_pbr::render::*`.
3. `#{MATERIAL_BIND_GROUP}` → `constants::MATERIAL_BIND_GROUP`.
4. `#ifdef/#else/#endif` → `@if(X) {} @else {}`; `#define_import_path` removed.
5. `alpha_discard(flags, alpha_cutoff, color)` signature.
6. `#[extract_app(RenderApp)]` on five extracted types.
7. `ui_widgets::Button` with explicit `Interaction::default()` in `editor.rs`.

**`bevy_atmos` API in use:** `AtmosPlugin::new(level, save_dir)`, `AtmosSun`, `AtmosCamera`, `knobs::{set, is_set}`, `weather::Weather{rain,snow,wind,wetness}`, `time::TimeOfDay{hours,..}`, `wet::{Wet, WetMaterial}`, `LookSet`. F9 opens its editor, F8 its flycam.

**Camera rules:** keep `Msaa::Off` (SSAO and TAA need it). Do not add Bevy's own SSR (needs deferred).

---

## 4. Global rules for every phase

1. **One task ID per commit**, message `P2.3: short text`. Run the acceptance checks first. Never commit red.
2. `cargo check --all-targets` must be warning-free, then `cargo test --release`. The machine has 15 GB RAM: never run two cargo builds at once.
3. All force, mass and tire code runs in `FixedUpdate`. `Update` is for input, UI and visuals.
4. Never fix a physics symptom with `lerp` in `Update`.
5. Every physics or logic change needs a test or a measured number in the commit message.
6. Never invent crate APIs. Read the `-0.20.1` directory in `~/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/`; 0.19.1 sources sit beside it and are wrong for us.
7. Bevy 0.20 idioms: buffered events are `Message`; observers are `On<E>`; `On<Add<T>>`; UI clicks use `ui_widgets::Button` + `Activate`; shaders are WESL. The `bevy-*` skills cover these.
8. If reality differs from this plan (names, line numbers, counts), trust the repo, record it in §10, and continue only if the intent is still clear. Otherwise stop and ask.

### Coordinates and the left/right rule
- Bevy/glTF: front **+Z**, up **+Y**. Blender: front **−Y**, up **+Z**. Blender `(x, y, z)` = Bevy `(x, z, −y)`.
- The driver sits at **+X**.
- **Suffixes are not consistent.** `*_FL`, `*_RL`, `Door_FL`, `Mirror_L`, `RearDoor_L`, `Fuel_Tank_Left` are at **−X** (passenger side). `Headlight_L`, `TurnSignal_L`, `Wiper_L`, `WindowCrank_L`, `Conn_Headlight_L`, and the new `SideGlass_L*`, are at **+X**.
- **Do not rename any of them.** Never derive a side from a suffix; use the sign of X. In player-facing text, `Door_FR` is the driver's door and `Door_FL` the passenger's.

### GLB naming contract
| Prefix | Meaning |
|---|---|
| `Part_*` | Detachable part; becomes `DetachablePart` |
| `Socket_Bolt_M<size>_*` | Empty under its Part; the outward bolt axis is local **+Z in Blender**, which becomes local **+Y in Bevy/GLB**; size sets the wrench: M6=10, M8=13, M10=17, M12=19, Lug/M14=21 |
| `Bolt_*` | Mesh under its socket |
| `Col_*` | Convex pick/drop proxy under its Part, **identity local transform** |
| `Conn_*` | Wire terminal |
| `Anchor_*` (new) | Empty marking a point code needs; replaces hard-coded offsets |
| `Tool_*`, `Item_*` | Workshop items |

- All node names must be unique across all GLBs. After 0D they are **frozen**: they are the save-game IDs.
- Mesh data names must start with the object name, or the loader registers a fake extra part.
- Never name a real child `Part_X_Something` under `Part_X`: the loader skips it.
- `Clamp`, `Hose`, `OilPan`, `OilFilter`, `Fuel` and `Radiator` inside socket names change behaviour.

---

## 5. Architecture

### 5.1 Module tree and migration map
```
src/
  main.rs                  window + BukhankaGamePlugin
  lib.rs                   pub mod plugins; pub use plugins::BukhankaGamePlugin;
  plugins/
    mod.rs                 BukhankaGamePlugin, SimSet ordering
    core/      state.rs (AppState, PlayState)  messages.rs  layers.rs (SimLayer, from inventory.rs)
               anchors.rs  settings.rs  i18n.rs
    assets/    loader.rs, registry.rs, tagging.rs, colliders.rs         <- assets.rs
    parts/     spec.rs (PART_SPECS)  detach.rs  bolts.rs  wear.rs       <- inventory, assets, gearbox_sim
    world/     garage.rs, terrain.rs, pbr_tiles.rs, lamps.rs            <- environment.rs
               weather.rs <- atmos_weather.rs   surface.rs   orders.rs
    vehicle/   wheels.rs  mass.rs <- vehicle_mass.rs  suspension.rs <- suspension_physics.rs
               axle_visuals.rs  tires.rs <- tire_physics.rs  jacks.rs  drivetrain.rs
               engine.rs <- engine_sim.rs  gearbox.rs <- gearbox_sim.rs  climate.rs
               wiring.rs <- flexible_wiring.rs  cargo.rs (new)
    fluids/    state.rs, service_points.rs, droplets.rs, puddles.rs     <- fluids.rs
    interact/  raycast.rs <- player.rs  hands.rs, items.rs, storage.rs <- inventory.rs
               sockets.rs, highlights.rs <- socket_behaviour.rs
    player/    controller.rs <- player.rs  character.rs <- player_character.rs  cab.rs <- cab_controls.rs
    fx/        particles.rs, audio.rs <- effects.rs  impact_audio.rs (new)
    ui/        theme.rs, hud.rs, prompt.rs, overlay.rs, tabs/*.rs, main_menu.rs, loading.rs  <- ui.rs
    save/      mod.rs, dto.rs, io.rs (new)
tests/   existing five files + glb_contract, mass, suspension, tires, parts, fluids, save
scripts/blender/uaz_tools.py      shared Blender helpers (§6)
tools/synth_audio.rs -> examples/synth_audio.rs   offline WAV generator (P7)
```

### 5.2 States
```rust
#[derive(States, Default, ..)]    enum AppState { #[default] Boot, MainMenu, InGame }
#[derive(SubStates, Default, ..)] #[source(AppState = AppState::InGame)]
enum PlayState { #[default] Running, Overlay }
```
- `SimState` is deleted. Driving or walking stays in `EngineSimState.driving_mode`.
- `Boot` ends when `registry.vehicle_ready && registry.tools_ready`.
- `Overlay` pauses `Time<Virtual>`, which stops `FixedUpdate` and Avian with it.
- Input systems for player, cab, engine, steering and hands run only `in_state(PlayState::Running)`.

### 5.3 System sets
```rust
#[derive(SystemSet)] enum SimSet { Inputs, Mass, Surface, Tires, Suspension }   // FixedUpdate, .chain()
#[derive(SystemSet)] enum FrameSet { Raycast, Interact, Cab, Engine, Fluids, Fx, Ui } // Update, .chain()
```
- `FrameSet::Cab` runs before `Engine`; this fixes the ignition-key race.
- Avian's sets live in `FixedPostUpdate`. In `FixedUpdate` and `PostUpdate`, ordering against `PhysicsSystems::*` does nothing: drop it, and order `PostUpdate` work against `TransformSystems::Propagate` only.

### 5.4 Shared components
```rust
// parts
struct DetachablePart { name, module, installed, required_bolts, mount_parent, mount_local_tf } // mass comes from PART_SPECS
struct PartCondition { kind: ConsumableKind, condition: f32 }            // 0..1
struct BoltSocket { name, size: BoltSize, tightness: f32, occupied: bool, parent_part, rest_local_pos, rest_local_rot, bolt_entity }
struct LooseFastener { size: BoltSize }
struct InstalledSensor(Collider)       // restored on reinstall
// items
struct PhysicalItem { id: String, kind: WorkshopKind, volume_l: f32, size: ItemSizeClass }
struct ItemMass { empty_kg: f32 }      // total = empty + litres * density
struct DropMaterial(ImpactMaterial)    // Steel, Rubber, Plastic, Glass, Fabric, Wood
struct CargoLocked { local: Transform }
struct ClearOfVehicle                  // may collide with SimLayer::Vehicle
// vehicle
struct TireState { pressure_bar, wear, punctured, compound, installed }
struct AnchorPoint { name: String }
```

### 5.5 Shared resources
`BukhankaRegistry` (`parts_by_name`, `sockets_by_name`, `connectors_by_name`, new `items_by_name`, `anchors_by_name`, `parsed: HashSet<VehicleModule>`), `VehicleFluids`, `EngineSimState`, `DrivetrainState`, `SuspensionState`, `JackState`, `HandsState`, `InteractionTarget`, `SurfaceState`, `CabinClimate`, `OrdersState`, `AtmosControlState`, new `GameSettings`, `Locale`, `HudModel`, `HeldCable`, `PuddleStats`.

`InteractionTarget` gains typed fields, and the UI must stop parsing strings:
```rust
struct InteractionTarget { entity, kind, title: LocKey, required_tool: Option<ToolReq>,
    bolts: Option<(u8, u8)>, condition: Option<f32>, pressure_bar: Option<f32>,
    leak: bool, valid: bool, actions: Vec<ActionHint> }
```

### 5.6 Shared messages (`#[derive(Message)]`, `core/messages.rs`)
| Message | Fields | Written by → read by |
|---|---|---|
| `PartDetached` / `PartInstalled` | `part, name` | parts → mass, fluids, fx, save |
| `BoltTurned` | `socket, delta, now` | parts → fx, hands |
| `FluidLost` | `kind, litres, at` | fluids → droplets |
| `PlaySfx` | `clip, at: Option<Vec3>, gain_db` | any → fx/audio (replaces `HandsState.pending_sfx`) |
| `Toast` | `text: String, level`; 8.1 changes `text` to `key: LocKey` and converts callers | any → ui |
| `ImpactHeard` | `material, impulse, at` | fx/impact_audio → audio |
| `SaveRequested` / `LoadRequested` | `slot` | ui → save |

### 5.7 Collision layers
| Layer | Memberships | Filters |
|---|---|---|
| Chassis compound | `Vehicle` | `World, Player, Item` (Avian needs **both** sides to accept each other; a just-released item still passes through because its own filter lacks `Vehicle`) |
| Cargo floor and walls (child of root) | `CargoBay` | `Item, Player` |
| Installed `Col_*` sensors | `Vehicle` | ray only |
| Loose item, just released | `Item` | `World, Item, CargoBay` |
| Loose item with `ClearOfVehicle` | `Item` | plus `Vehicle` |
| Player | `Player` | `World, Vehicle, CargoBay` |

`SimLayer` = `World` (default), `Player`, `Item`, `Vehicle`, `CargoBay` (new).
**Avian 0.8 ray queries check only a collider's memberships, never its filters.** `CollisionLayers::new(Item, NONE)` does not hide anything from the crosshair. To hide a collider, insert `ColliderDisabled`. The crosshair ray must leave `CargoBay` out of its mask, or its solid-hit check treats those colliders as walls.

### 5.8 Execution order
```
R0 → R1 → R2 → 0A → 0B → 0C → 0D (names frozen) → 1 → 2 → 3 → 4 → 5 → 6 → 7 → 8 → 9
```
R0–R2 are groundwork the ten phases depend on. After R2, Phase 1 (except 1.8, which needs the 0A UVs) and Phase 8 may run before Blender work if the owner prefers. Phase 3 needs 0C, 0D and Phase 2. Phase 9 needs 0D.

---

## Phase R: Groundwork · `[Sonnet 5.6]`

**R0. Safety net**
1. Ask the owner to save and close any other session editing `uaz452_master.blend` (it was saved at 16:16, 16:18 and 16:19 by someone during the audit).
2. `git init`. `.gitignore`: `/target`, `*.blend1`, `.claude/settings.local.json`. Commit everything else as `baseline`. Tag `baseline`.
3. Confirm by grep that nothing in `src/bukhanka` or `src/main.rs` names these, then `git rm`: `src/{audio,car_loader,catalog,driving,mechanic,passport,powertrain,qa,ui,winter,world}.rs`, `tests/sim_tests.rs`, `scripts/upgrade_golf4_1to1.py`, `assets/models/{chassis_golf4,engine_azd_block,engine_azd_head_timing,engine_azd_intake_exhaust,gearbox_02k,golf4_fasteners_backup,wiring_ecu}.glb`, `assets/{ETKA_AZD_GOLF4_CATALOG,GOLF4_2001_AZD_TECH_PASSPORT}.md`, `assets/golf4_azd_scenes.blend*`. Second commit. **Do not confuse `src/ui.rs` with `src/bukhanka/ui.rs`.**
4. Keep `uaz453_master.blend` and `assets/uaz452_bukhanka.blend` (the first still holds the fastener prototypes).
5. Add `serde`, `ron`, dev `serde_json`. Set `[profile.dev] debug = "line-tables-only"`.
6. Move the old plan to `docs/archive/`.

**R1. Move-only migration.** No behaviour change except ordering.
1. `git mv src/bukhanka src/plugins`; change `lib.rs`; replace `super::x` with `crate::plugins::x`; in tests replace `my_golf_4_car::bukhanka::` with `my_golf_4_car::plugins::`. Check, test, commit.
2. Move files into the §5.1 folders. Check, test, commit.
3. Split `inventory.rs`, `assets.rs`, `ui.rs`, `player.rs`, `socket_behaviour.rs`, `environment.rs`, `fluids.rs`, one commit each. Move items unchanged; widen visibility to `pub(crate)` only where needed.
4. Add `SimSet` and `FrameSet` (§5.3) and place every system in one.

**R2. Unblockers**
1. **X2** Replace the counter with `registry.parsed.insert(module)`. `vehicle_ready` = all five of `FrameSuspension, Engine, Transmission, Body, Wiring` parsed; `tools_ready` = tools and both jacks. Evaluate it before **every** return path. Use the enum's real variant names.
2. **X1 guard** In the `Col_` branch insert `Transform::IDENTITY`. Safe: every other `Col_` already has one.
3. **X4 fallback** For each `Part_*` with no usable `Col_*`, build a convex hull from its own mesh as a `Sensor` on `SimLayer::Vehicle`. Skip `Part_Body_MainShell`. For the block and gearbox case use `Collider::convex_decomposition_from_mesh`, not one hull.
4. Messages, then internals:
   - Create `core/messages.rs` with every §5.6 message and register each with `add_message`. Write `PartDetached` in all three existing detach branches of `handle_mechanic_interactions`, and `PartInstalled` in the reinstall and spare-swap branches. `PlaySfx` replaces `HandsState.pending_sfx` later, in 2.9.
   - Internals (`GEARBOX_INTERNAL_PARTS`, pistons, rods, crank, head gasket, rocker shaft) are targetable only when their cover is off: insert or remove `ColliderDisabled` on those messages, and set the initial state once at `vehicle_ready`.
5. **X3** `Pickable::IGNORE` on `Hud_FrostOverlay`, its `FrostEdge` child, and every passive HUD root. `GlobalZIndex`: HUD 0, menu 10, loading 100. Show frost only when `driving_mode`.
6. **X5** Remove the wingnut's bolt behaviour: it is a hand-removed part (skip `Socket_Bolt_M6_AirFilter_Wingnut`).
7. **X6** In the raycast test `PhysicalItem` first; gate seat and hinge branches on `part.installed`; remove `HingePart` on detach and restore it on install.
8. Stop reinstalled parts losing targeting: store `InstalledSensor` on detach, reinsert its collider on install.
9. Hide sockets on removed parts with `ColliderDisabled` as well as `Visibility::Hidden`.
10. Add `Anchor_*` parsing into `registry.anchors_by_name`, with `anchor_or(name, fallback: Vec3)` that warns once.
11. Fix dead lookups: `Part_Frame_FuelTank_L/R` → `Part_Fuel_Tank_Left/Right`; delete the `Harness_` branch and the aliases that name no node: `Part_Needle_Speedo`, `Part_Needle_Ammeter`, `Part_Wheel_FL/FR/RL/RR`, `Part_Body_HandbrakeLever`.
12. Swap the driver/passenger door labels (`player.rs:825-826, 970-971`).
13. `spawn_fp_character_rig` creates 5 materials every frame: move creation behind the existence check.
14. Skip `WiringConnector` for the 11 `Conn_*` nodes in GLBs 01–03. Seven duplicate GLB 05; four have no partner.

**Acceptance**
- [ ] `git log` shows baseline, cleanup, then migration commits.
- [ ] `cargo check --all-targets` clean; the five existing test files pass.
- [ ] New `tests/parts_tests.rs`: `vehicle_ready` is true for every order of the module load events, and never before all five.
- [ ] In game: loading screen always clears; menu buttons click; crosshair names the doghouse at the doghouse; a dropped door can be picked up.

```
Read PLAN.md sections 1-5 and "Phase R". Execute R0, then R1, then R2, one commit per numbered item, no scope beyond Phase R.
R1 is move-only: if a step needs a logic change other than SimSet/FrameSet ordering, stop and tell me.
After each of R0/R1/R2 run cargo check --all-targets and cargo test --release, then report results and anything that differed from the plan.
```

---

## 6. Blender working rules (0A–0D)

**Before any edit**
1. `get_addon_status`, `get_scene_info`; confirm the open file is `uaz452_master.blend` and `bpy.data.is_dirty` is `False`. If dirty, stop and ask.
2. Save a copy: `bpy.ops.wm.save_as_mainfile(filepath=".../uaz452_master_pre0A.blend", copy=True)`. One per phase.
3. Re-read positions. Numbers here date from 2026-12-22 16:19.

**Shared script** `scripts/blender/uaz_tools.py`, loaded with `exec(compile(open(p).read(), p, 'exec'))`:
| Function | Does |
|---|---|
| `backup(tag)` | Copy as above |
| `tri_report()` | Evaluated triangles per collection and per Part, against budget |
| `reset_col_transforms(names)` | `matrix_parent_inverse` and `matrix_basis` to identity |
| `cut_hole(socket, through=False)` | See 0C |
| `hole_test()` | Audit method: centre rays vs ring at 1.0 d, plus inward wall faces; run it on a control plate first |
| `overlaps(a, b)` | BVHTree face pairs and their bounding box |
| `clean_mesh(obj)` | Loose verts, zero-area faces, doubles at 0.0001 m |
| `finish_shading(obj)` | Smooth, sharp edges over 35°, Weighted Normal modifier (keep sharp) |
| `export_module(n)` | Exports one GLB, then restores visibility and selection |

**Export rules**
- Per collection, `use_selection=True`, `export_apply=True`, +Y up, no cameras, no lights, no animation. Read enum values from `bl_rna`; do not hard-code them.
- `Col_*` objects live in hidden `COL_Colliders`. Unhide it, select each module object plus its `Col_*` children, export, re-hide.
- `COL_Studio_Ref`, `07` and `08` never go into 01–06.
- Lamp and jack GLBs must have their root node at the origin, because code places them. Set location to 0,0,0 for the export and restore it afterwards.
- **Do not re-export `fasteners.glb`:** `00_Fasteners_Library` is empty. 0C.1 rebuilds it first.
- Re-exporting 02 today would drop `Bolt_M6_AirFilter_Center`. That is intended after R2.6.

**Pitfalls**
- `matrix_world` is stale for objects in hidden collections. Compose `parent @ matrix_parent_inverse @ matrix_basis`.
- Most parts are many overlapping closed shells (ladder 86, block 27). A whole-object Boolean deletes geometry; work on one shell.
- `look` shows neighbours and clips close geometry. Confirm holes with a raycast.
- Moving a Part origin breaks code offsets. Add the `Anchor_*` first and make the code use it.
- The three images in `references/uaz452_interior/` are copies of exterior blueprints. There is **no interior reference** in the repo.

**Triangle budgets (hard limits, `Col_` excluded)**
| Module | Now | Budget |
|---|---|---|
| 01 | 114,838 | 75,000 |
| 02 | 38,092 | 50,000 |
| 03 | 32,764 | 42,000 |
| 04 | 39,291 | 60,000 |
| 05 | 4,816 | 6,000 |
| 06 | 13,568 | 18,000 |

---

## Phase 0A: Exterior 1:1 and mesh cleanup · `[Opus 5.6]` for 0A.3–0A.5, `[Sonnet 5.6]` for the rest

**Collections:** `04_Body_Bukhanka`, `COL_Colliders`, `COL_Studio_Ref`, `01_Frame_Suspension` (bumpers, ladder kick-ups, front shock towers), `02_Engine_UMZ417` (headlight bulbs only), `05_Wiring_Electrical` (`Conn_Headlight_*` only).
**Rust:** `assets/loader.rs` (chassis compound, headlight spots), `interact/sockets.rs` (door handles), `vehicle/mass.rs`.
Opus is needed for the nose and shell reshape: it is free-form surface work judged by eye. Coordinates below are Blender metres. Values marked ~ come from blueprint pixels (±0.03): tune them against the aligned planes.

**0A.1 Reference planes first.** They are misplaced and mis-scaled today.
| Plane | Display size | Location | Rot Z |
|---|---|---|---|
| Side | 5.610 | (2.40, 0.040, 0.778) | unchanged |
| Front | 2.724 | (0.052, −3.10, 0.891) | unchanged |
| Rear | 2.682 | (−0.071, 3.10, 0.862) | unchanged |
| Top | 5.103 | (0.051, −0.047, −0.02) | **+90°** (now −90°) |

Repoint images to `references/uaz_bp_*.png`. Trust printed labels over pixels for heights in the side view.

**0A.2 Colliders.** `reset_col_transforms` on all `Col_Body_*` except `MainShell`, plus `Col_Lever_Handbrake` (17 objects; steering wheel and column also have doubled rotation).

**0A.3 Nose, windscreen, forehead** `[Opus]`
- Nose centreline to y −2.10 (now −2.166 at z 1.05).
- Cowl shelf curving from the crest (z ~1.30) back to the glass base.
- Glass centreline from (y −1.88, z 1.38) to (y −1.69, z 1.83).
- Front drip rail edge from y −1.928 to ~−1.70. Rebuild the rail as one closed sweep at z ~1.87, x ±0.905, flush at the corners. This removes the "horns".
- Delete the centre post. Replace `Windshield_L/R` with **`Part_Body_Windshield`**: ~1.70 m wide at the base, 1.55 m at the top, corner radius 0.08, bowed. Seal is one swept loop 0.024 wide.
- Move wipers, sun visors, mirror and A-pillars with it. The dashboard front edge (y −1.942) would sit ahead of the new glass: shorten the dash top to y ≥ −1.86.

**0A.4 Grille** `[Opus]` (owner decision: match references)
- `Part_Body_FrontGrille`: bottom half-width 0.42, top 0.28, z 0.71–0.95, upper corner radius 0.05, frame lip 0.03.
- Recess the mesh 0.03 behind the skin with a black cavity behind it. Joined diamond lattice, **≤ 600 tris**, `MAT_Body_BlackTrim`, matte. No chrome (today 156 loose chrome slats).
- Widen the shell aperture and cavity to suit. Move `Socket_Bolt_M6_Grille_01..04` to the corners.
- Raised panel above: 0.455 × 0.128, z ~1.03, corner radius 0.02, raised 7 mm. Close the open emblem ring.

**0A.5 Doors, floor, arches** `[Opus]`
- Cargo door to y −0.33..+0.60 (now −0.590..0.035), hinge edge at y −0.33. Move its opening, sockets, bolts and the −X windows.
- Cab doors: front edge from y ~−1.42 (z 1.82) to ~−1.80 (z 0.59); rear edge at ~−0.83 (now −0.67).
- Barrel hinges radius 0.010, length 0.07; cab doors at z **~0.73 and ~1.25** (tune against the planes). Move the hinge sockets with them, no renames. Door origin **on the pin axis**.
- Recessed seams 6 mm wide, 8 mm deep around all five doors.
- **Cut the floor slab inside the covers**, leaving no open gap to the road:
  - radiator bay x −0.385..0.385, y −1.94..−1.73
  - engine x −0.385..0.280, y −1.73..−0.70, plus an oil filter pocket to x 0.335 at y −1.00..−0.88
  - tunnel front x −0.24..0.24, y −0.76..−0.35; tunnel rear x −0.205..0.205, y −0.36..−0.06
- **Real wheel wells:** front |x| 0.48–0.95, y −1.62..−0.68; rear |x| 0.46–0.95, y 0.70–1.60 (also clears the rear rail kick-up and shock towers); clear to z 0.86.
- **Front frame towers** (ladder kick-ups, shock brackets and tops at |x| 0.31–0.50, y −1.35..−0.95) also pierce the floor: lower them to z ≤ 0.735, cut the slab there and close it with a cover plate, top at z 0.745, where the lever bases sit.
- Delete the step boxes crossing the tyres; new step at y −1.80..−1.64, z 0.59.

**0A.6 Lamps, bumpers, plates**
- Headlights to x ±0.57, turn signals to x ±0.63, same z, y following the new nose skin, with sockets, `Part_UMZ417_HeadlightBulb_L/R` and `Conn_Headlight_*`. Parabolic chrome bowl, clear lens (alpha 0.16), visible bulb. Add `Anchor_Headlight_L/R`.
- Front bumper: one closed sweep, x ±0.95, z 0.598–0.712, front face y −2.145.
- Delete `Part_Frame_Bumper_Front/Rear` with sockets, bolts and colliders. Rear bumper z 0.534–0.644, face y **2.150** (top view; corrected in 0A: the 1147 mm label is the tow hitch tip, not the bumper).
- `Part_Body_Plate_Front` 0.52 × 0.112 on the bumper and `Part_Body_Plate_Rear`: fictional text, not the photo's.

**0A.7 Windows and trim**
- Split side glass out of the shell: `Part_Body_SideGlass_L1..L3` on **+X** and `_R1.._R2` on **−X**, numbered front to rear; the −X panes sit between the cab and cargo doors, and behind the cargo door (y > 0.60). Corner radius 0.07. One continuous four-sided seal ring per window. Rear door window corners the same.
- Roof ribs to x ±0.80. Crown lowered 0.017 so the hatch top is 2.101; lower `Part_Elec_CabinLamp` and its socket (module 04) with it.
- Fuel flaps 0.10 × 0.15 at z 0.90: `Part_Body_FuelFlap_R` (+X) at y 0.05; `Part_Body_FuelFlap_L` (−X) at y **−0.55**, on the pillar ahead of the cargo door. Rounded mirrors on one arm, handles with a recessed cup.
- `Anchor_DoorHandle_FL/FR/CargoR/RearL/RearR` at the real handle meshes. Add a handle to `RearDoor_L` (it has none).

**0A.8 Cleanup.** Delete 320 loose verts in the shell. Fix 14 non-manifold edges. Replace the four 17-valence fans. Trim the internal panel poking through at the lower windscreen corners. UV-unwrap all 20 nodes without `TEXCOORD_0`, layer name `UVMap`. `finish_shading` on all.

**0A.9 Code companion, same commit as the export.** Door handles, headlight spots and door mass points read anchors or part transforms. Update the chassis compound (`-X` wall z range, step ledges, nose at z 1.98) to the new door and nose.

**Acceptance**
- [ ] `overlaps(tyre, MainShell)` = 0 at hub offsets −0.152, 0, +0.088 and steer ±0.56 rad.
- [ ] `overlaps(MainShell, …)` = 0 for `Part_Frame_Ladder` and all four `Part_Susp_Shock_*`.
- [ ] Upward rays through the doghouse opening hit the engine, not the floor.
- [ ] Front, side and rear `look` renders beside the blueprint: edges within 0.03 m.
- [ ] No N-gons, loose verts or non-manifold edges in `MainShell` or any part made or edited in 0A; 04 ≤ 60,000 tris. (The rest of 04 is cleaned in 0B.)
- [ ] `tests/glb_contract_tests.rs`: every `Col_` has an identity transform; no cameras or lights; all names unique; every Part/Tool/Conn string in `src/plugins` is a node name or a prefix of one.
- [ ] In game: all five doors open on their hinges and the handle prompt sits on the handle.

```
Read PLAN.md sections 4 and 6 and "Phase 0A". Back up the .blend, then do 0A.1 to 0A.9 in order through BlenderMCP, checking `look` after each step.
Match references/uaz_bp_*.png and uaz_452_front_q.jpg: trapezoid black mesh grille, one-piece windscreen, no body rescale, no node renames.
Export 01, 02, 04 and 05, update the listed Rust offsets in the same commit, add tests/glb_contract_tests.rs, and report every acceptance item with renders.
```

---

## Phase 0B: Interior and interactive cab · `[Sonnet 5.6]`

**Collections:** `04_Body_Bukhanka`, `05_Wiring_Electrical`, `03_Transmission_Drivetrain` (levers and boots only), `01_Frame_Suspension` (steering box and drag link only). **Rust:** `assets/tagging.rs`, `player/cab.rs`.
**Ask the owner first** for real UAZ-452/2206 cab and cargo photos. Without them, proportions are estimates; say so in the report.

Already present; keep names and origins, except the front seats (they rise with the tubs) and the two controls in 0B.3: 5 needles, 5 switches, choke, selector, handbrake, 3 pedals, gear and transfer levers, wheel, column, seats, benches, glovebox lid, grab handle, mats, visors, 4 latches.

| Task | Work |
|---|---|
| 0B.1 Dash | Face UVs + numeral textures: speedo 0–120 km/h, coolant 40–120 °C, oil 0–6 bar, ammeter −30..+30 A, fuel 0–1. One glass disc per dial. Bezels hollow, 128 → 48 faces. Visor lower edge to z 1.350 (it hides the speedo top) |
| 0B.2 Needles | **Neutral pose is straight up, identity Z rotation.** Artwork: minimum at −135°, maximum at +135°, clockwise as the driver sees it |
| 0B.3 Heater clash | `Part_Switch_CabinLight` and `Part_Lever_Choke` poke through the heater grille. Leave the grille; move the switch to x 0.010 and the choke to x 0.100, same y and z |
| 0B.4 Glovebox | Real cavity 0.46 × 0.13 × 0.18; lid keeps its bottom-edge hinge; `Anchor_Glovebox` |
| 0B.5 Doghouse | Split the front shroud into fixed `Part_Body_RadiatorShroud`. Lid: keep the +X base line at x 0.298, because levers, latches and sockets sit there. Add two local bulges: alternator, outer skin x 0.306 at y −1.45..−1.24, z ≥ 0.82; oil filter, outer skin x 0.350 at y −1.04..−0.86, z 0.73–0.87. Clear the rear wall around the bellhousing. Keep 4 latches and 6 sockets |
| 0B.6 Doors | Inner cards with armrest. Parent `Part_Door_WindowCrank_L` (x +0.908) to `Door_FR` and `_R` to `Door_FL`. Split glass: `Part_Door_Glass_FL/FR`, travel 0.36 m down |
| 0B.7 Levers | Rubber boots as separate meshes. Separate the two transfer levers by ≥ 0.04 in x and clear the driver seat (148 overlapping pairs) |
| 0B.8 Column | Fix 42 non-manifold edges. The steering box is on the **passenger side (−X)** today. First mirror `Part_Susp_SteeringBox` and `Part_Susp_DragLink`, with sockets, bolts and `Col_*`, to +X (keep names), check overlaps with every neighbour, then join the column's lower end to the box. `Anchor_SteeringWheel_Grip_L/R` on the rim |
| 0B.9 Rear bay | Plywood floor with cut lines, wheel tubs matching the 0A wells, roof ribs, side ribs, second lamp `Part_Elec_CabinLamp_Rear`, `Part_Body_FoldingTable` (hinge origin at the wall edge, 2 × `Socket_Bolt_M6_FoldTable_*`), close floor gaps at x 0.86, y −1.70 and y 1.95 |
| 0B.10 Seats | On the front wheel tubs at the 0A height, 22 N-gons each removed, vinyl UVs |
| 0B.11 Bolts | Add the missing bolt meshes: `M6_Glovebox_L/R`, `M6_CabinLamp` |
| 0B.12 Ignition | Delete `Part_Elec_IgnitionSwitch`; move its socket to the dash key and check `engine` and `wiring` references |

**Code companion**
- Glovebox angle **−1.42** (now it opens into the dash).
- New hinge kind `FoldingTable`, axis X, 1.57 rad.
- Window cranks move the glass: 5 turns = 0.36 m.

**Acceptance**
- [ ] Renders from the driver's eye (0.615, −1.05, 1.62): all five dials fully visible and readable.
- [ ] `overlaps` of the doghouse with every `Part_UMZ417_*` and `Part_Drive_*` = 0, closed and open, including `GearLever` and both `TransferLever_*`.
- [ ] No N-gons, loose verts or non-manifold edges anywhere in 04.
- [ ] In game: glovebox opens toward the seat, table folds, window glass moves.

```
Read PLAN.md sections 4 and 6 and "Phase 0B". Ask me for interior reference photos before modelling; if I have none, continue with the listed dimensions and mark them as estimates.
Do 0B.1 to 0B.12 through BlenderMCP, keep every node name, and every origin except the front seats, cabin light switch and choke, then make the listed code companion changes.
Export 01, 03, 04 and 05, run the glb contract tests, and report each acceptance item with driver-eye and cargo-bay renders.
```

---

## Phase 0C: Bolt holes, flanges, separable parts · `[Sonnet 5.6]`

**Collections:** `00`, `01`, `02`, `03`, `04` (sockets, holes, colliders), `05`, `COL_Colliders`. **Rust:** `vehicle/suspension.rs`, `vehicle/gearbox.rs`, `parts/spec.rs`.

**0C.1 Fastener library.** Recreate seven objects in `00_Fasteners_Library` linking the existing mesh data: `Bolt_M6_10mm`, `Bolt_M8_13mm`, `Bolt_M10_17mm`, `Bolt_M12_19mm`, `Lug_Nut_M14`, `U_Bolt_Axle`, `Hose_Clamp`. Re-export `fasteners.glb` only after all seven exist. Phase 2 spawns loose bolts from it.

**0C.2 Clearances first** (moving parts after cutting holes wastes work)
| Object | Fix |
|---|---|
| `Part_Susp_Shock_RL/RR` + mounts | Stand them **above** the spring: lower eye on top of the U-bolt plate (z ≥ 0.51), body centre \|x\| 0.563, staying within \|x\| 0.535–0.592 (rail 0.530, tyre 0.606). Moving them straight inboard would pierce the leaf pack. Check against springs too |
| `Part_Frame_Ladder` rear brackets | Trim to \|x\| ≤ 0.59 at y 0.98–1.06 |
| `Part_Susp_DragLink` | Now on +X (0B.8): clear the FR tyre at full lock and full droop, ~0.04 m inboard |
| `Part_Drive_ShiftLinkage` | Re-route clear of ladder, starter and block |
| `Part_Susp_SteeringBox` | Now on +X: clear of `LeafSpring_FR` and ladder |
| Driveshafts | Already clear of frame and engine at rest. Check at hub −0.152 and +0.088; clearance ≥ 0.015 |

**0C.3 Seat every bolt.** 51 heads sit > 6 mm off their part. Worst: `MufHang_F` 95 mm, `Taillight_L/R` 74, `SteerCol_Dash` 61, `RearBench_*` 33, `SteerWheel_Nut` 25, `TP_Hanger` 23, `TankStrap_*`. Rotate `GBRet_01..04` to face Blender −Y. Move the 20 oil pan sockets inboard, or widen the block rail, so shanks enter the block.

**0C.4 Holes at every non-U-bolt socket, 01–05.** Count them at run time: 356 before 0A; −8 frame-bumper, +2 table, +1 drain plug gives **351**. `HoseClamp` sockets get no hole. d is nominal thread size:
- Radius **0.55 d**, depth **1.5 d**, 12 sides, dark material `MAT_Hole_Dark`. Through-hole where the plate is thinner than 1.5 d.
- `cut_hole`: find the shell under the socket, separate only that shell, Boolean difference (exact solver), check it is still manifold, join back, restore the object and mesh-data names.
- If the shell is open or the Boolean fails, **model a mounting ear or boss** (radius 1.4 d, height 0.8 d) with the hole in it. Never leave a bolt on a smooth slab.
- Lug seats: 60° cone around the hole. M6 sheet-metal screws: countersink 0.15 d.
- Rims are skipped here: 0C.6 models their lug holes. Order: oil pan, head, block, gearbox, bellhousing, transfer case, axles, driveshaft flanges, then the rest. About 58 tris each, 21k total.

**0C.5 New and split parts**
| New node | Notes |
|---|---|
| `Part_UMZ417_DrainPlug` | Pan bottom, z ~0.513; `Socket_Bolt_M10_DrainPlug`; `Anchor_DrainPlug` |
| `Part_UMZ417_Dipstick` | Tube on the block; origin at the handle; `Anchor_Dipstick` |
| `Part_Drive_Gear_4th` | Constant-mesh gear on the input shaft. 4th is direct drive, so it seats on `InputShaft` |
| `Part_Wheel_Tire_Spare` | Split from `Part_Wheel_Spare`, which becomes the rim. Make it a **child of `Part_Wheel_Spare`**, like the road wheels |
| `Socket_Bolt_M6_HoseClamp_Upper_01/02`, `_Lower_01/02` | Existing `Hose_Clamp_*` meshes as children |

Rename `Socket_Bolt_M8_TP_Clamp` to `Socket_Bolt_M8_TP_Band`: "Clamp" makes the code treat a tailpipe bolt as a coolant hose. Hoses get flanged ends.

**0C.6 Wheels (do this before 0C.4).** One rim (≤ 2,800 tris, deep dish, 5 lug holes, 5 vent slots) and one tyre (≤ 4,100 tris, bulged sidewall, 3D lug blocks), shared by all five wheels. Tyre 0.745 × 0.229 m. Name mesh data `Part_Wheel_Tire_Shared`-style only if the loader test passes; otherwise keep per-object mesh names. No N-gons (237 per rim now).

**0C.7 Colliders.** Rebuild to the part's real size:
| Proxy | Shape |
|---|---|
| Tyre / rim | 12-gon cylinder, axis X: r 0.3725 × 0.229 / r 0.2205 × shared rim width. Spare: same, axis **Z** (it lies flat) |
| Flywheel | Cylinder, axis Y: r 0.17 × 0.03 |
| Driveshafts | r 0.055 × 0.566 front, 0.938 rear |
| Tanks | 0.383 × 0.842 × 0.41 box |

Add `Col_*` for the parts in §9 **and every other `Part_*` in 01–05 without one** (mats, glovebox lid, grab handle, lamps, mirrors, visors, wipers, latches, cranks, cabin lamps, choke, selector, 5 switches, and all parts added in 0A–0C). Then delete the matching hand-written sensors in the loader. Delete loose verts in proxies (2,185 in `Col_Body_MainShell`). Keep the small ones (cap, relay): they are pick sensors, not physics load.

**0C.8 Wiring.** 05 holds no wire meshes, so there is nothing to delete. Snap each `Conn_*` to its terminal within 1 mm and delete the 11 `Conn_*` empties in 01–03. Keep all 22 in 05.

**0C.9 Anchors:** `Anchor_Yoke_FrontAxle` ~(0.110, 0.388, 0.904) Bevy, `_RearAxle` ~(0.060, 0.390, −0.905) Bevy, `_TC_Front`, `_TC_Rear`, all on the flange centres; `Anchor_Shock_<corner>_Top/Bot`, `Anchor_Spring_<corner>_Front/Rear/Axle`, `Anchor_Jack_<corner>`, `Anchor_RadiatorCap`, `Anchor_OilFiller` (valve cover top, **height** ~1.23 m), `Anchor_FuelFiller_L/R` (at the 0A.7 flaps), `Anchor_Exhaust_Tip`.

**Code companion:** yoke constants read anchors; `Gear_4th` joins `GEARBOX_PARTS`, `GEARBOX_INTERNAL_PARTS` and `check_gear_engage(4)`; fuel leak and coolant token lists use the new names.

**Acceptance**
- [ ] `hole_test()` passes its control plate, then every counted socket. Report passed / counted (expected 351).
- [ ] Head-seat gap ≤ 1 mm for every bolt.
- [ ] `overlaps` = 0 for every pair in 0C.2, at rest and at both suspension limits.
- [ ] Budgets met for 01, 02, 03, 04, 05. Contract tests pass; every `Part_*` has a `Col_*` except `MainShell`.
- [ ] Renders: oil pan, head, rim and driveshaft flange with bolts hidden, showing holes.

```
Read PLAN.md sections 4, 6, 9 and "Phase 0C". Back up the .blend, write scripts/blender/uaz_tools.py including hole_test with a control plate, then do 0C.1 to 0C.9 in order, with 0C.6 before 0C.4.
Cut holes shell by shell, never a whole-object Boolean; where a cut fails, model a boss or ear with a hole. Re-run hole_test and overlaps after every module.
Export fasteners, 01, 02, 03, 04 and 05, make the listed code changes, and report counts (holes, gaps, overlaps, tris) for every module.
```

---

## Phase 0D: Tools, containers, backpack · `[Sonnet 5.6]`

**Collections:** `06`, `07`, `08`. All listed tools and items exist already. **Do not remodel what passes; finish it.**

| Task | Work |
|---|---|
| 0D.1 Anchors | `Anchor_Grip_<Node>` on every tool and item (Bevy axes: +Y up through the fist, +Z away from the palm; in Blender that is +Z and −Y). `Anchor_Head_<Node>` at the working end of wrenches, ratchet, sockets, screwdriver, plug, lug and filter wrenches. **Do not move origins:** `held_pose_for` depends on them |
| 0D.2 Jaws | Wrench jaws really 10/13/17/19 mm across flats + 0.2 mm; socket bores the same; stamped size |
| 0D.3 Lids | `Part_Toolbox_Lid` and `Part_Backpack_Flap` origins on the hinge axis; both with `Col_*`; hollow interiors; slots `Anchor_Slot_Toolbox_01..08`, `Anchor_Slot_Backpack_01..10` |
| 0D.4 Jack | One rigid piston cannot rise 0.28 m from a 0.185 m body. Two stages: `Part_Jack_Piston` (inner, saddle, 0.28 m) and new `Part_Jack_Sleeve` (outer, 0.14 m), each ~0.165 long, ≥ 0.02 overlap. Same for 5T (`Part_Jack_Sleeve_5T`, 0.38 / 0.19). `Anchor_Jack_Pad` on the inner stage. Code: piston `lift`, sleeve `lift × 0.5` (now `lift × 0.72`) |
| 0D.5 Containers | Jerrycan, oil and coolant jugs, pan: real openings, `Anchor_Spout_<Node>`; an inner surface mesh `Part_FluidLevel_<Node>` for pan and jugs |
| 0D.6 New | `Item_FootPump` as a mesh (built from primitives in code today); shelf spares `Item_Spare_AirFilter`, `_OilFilter`, `_FuelFilter`, `_SparkPlug`, `_Rotor`, `_VBelt`, `_Piston`, `_ConRod`, `_Tire_Summer`, `_Tire_Winter`, `_Tire_Studded`, linking the part meshes, and `_Chains` (new, ≤ 600 tris); a shelf node position `Garage_PartsShelf` in `world/garage.rs` |
| 0D.7 Colliders | Add for four sockets, plug wrench and both workshop jacks |
| 0D.8 UVs | 08 jacks and 07 lamps. Move `Lamp_Wall_FluorescentT8` off the scene origin **in the .blend only** (§6 export rule) |
| 0D.9 Freeze | Write all node names to `docs/glb_names.txt`. From here renames need a save migration |

**Acceptance**
- [ ] Contract tests cover every anchor above, and check that lamp and jack root nodes have zero translation. 06 ≤ 18,000 tris.
- [ ] Render of all tools laid out, and of toolbox and backpack open.
- [ ] `docs/glb_names.txt` committed and compared by a test.

```
Read PLAN.md sections 4 and 6 and "Phase 0D". The tools already exist: add anchors, hinge origins, openings, colliders, UVs and the new spare items, and do not remodel or move origins.
Export 06, both jacks and the lamps, then add the anchor checks and the docs/glb_names.txt freeze test to tests/glb_contract_tests.rs.
Report each acceptance item with a render of the full toolkit and one of the open toolbox and backpack.
```

---

## Phase 1: World, `bevy_atmos`, surfaces · `[Sonnet 5.6]`

**Files:** `plugins/world/*`, `player/controller.rs` (camera), `looks/bukhanka_yard.txt`. **Do not edit `crates/bevy_atmos`.**
Works already: atmos plugin, sun, weather presets, SSAO, TAA, volumetric fog, AgX, bloom, garage, pit (floor y −1.58, 7 steps), yard, clearcoat paint.

| Task | Work |
|---|---|
| 1.1 Clock | The `time.hour` knob freezes `time.speed`. On a preset: set `time.hour`, and once `TimeOfDay.hours` matches, `knobs::set("time.hour", None)`. Remove `time.hour` from the look file |
| 1.2 Seeding | Seed a knob only if `!knobs::is_set(key)`; `AtmosControlState.dirty` defaults to `false` |
| 1.3 Fog toggle | `fog.distance = 0` means "leave alone". When off, remove `DistanceFog` from the camera and set `shafts.strength = 0` |
| 1.4 Volumetrics | Knob `shafts.steps = 28`, or atmos overwrites the game's `VolumetricFog` |
| 1.5 Normal maps | Call `generate_tangents()` on every code-built mesh with a normal map. Without tangents Bevy ignores the map silently |
| 1.6 Texture quality | 1024 px tiles for concrete, dirt and brick; mip chain; anisotropy 8 |
| 1.7 Concrete | Oil stains (roughness 0.25, dark), cracks, tyre marks, pit edge wear |
| 1.8 Van paint | Base `#4F5B33`, roughness 0.36–0.55 by dirt mask, clearcoat 0.42; dust low, rust at seams; chips. Uses the 0A UVs. Bake to PNG |
| 1.9 Wetness | Van wetness has its own value: +1/60 per s outdoors in rain, −1/180 per s otherwise, and no gain on the garage pad (\|x\| < 6.4, −6.6 < z < 12.2). Handle `Added<RainReactiveSurface>` |
| 1.10 Terrain | Tensor grid over the existing ±115 m: x cells 0.16 m for \|x\| ≤ 11, z cells 0.25 m for z 12–70, **3 m cells outside** (~120k tris; 2 m breaks the limit). Replace the hard −0.18 m mud steps in `terrain_height_at` with a 1.0 m wide smoothstep at each circle's edge. Force grid lines at the pad and garage walls: this closes the 0.7 m trench. Mesh and trimesh collider from the same buffer. ≤ 150k tris |
| 1.11 Season | `snow_depth` starts at **0**, temperature from the preset (Clear +12, Rain +8, Snowfall −6). Blend a snow layer on terrain by `snow_depth / 0.10` |
| 1.12 Surface order | In `surface::sample`, mud wins over snow thinner than 0.10. μ falls continuously with wetness, not at a threshold |
| 1.13 Ruts | Keep the 0.28 m Gaussian ruts, 0.72 m off the road centre; now they exist physically |

**Pitfalls**
- Never write `time.hour` every frame.
- TAA ghosting on rain and smoke was not observed. Look for it and report.
- Trimesh must be static. Never rebuild it at runtime.

**Acceptance**
- [ ] First launch log has no shader or pipeline errors.
- [ ] With `time.speed = 6`, `TimeOfDay.hours` advances 0.10 h in 60 ± 1 real seconds. A preset jumps, then keeps running.
- [ ] Fog off really removes fog. Grazing light shows brick and concrete relief.
- [ ] A wheel drops into a rut and the body rolls. `terrain_height_at` vs mesh error < 0.03 m (test, 2,000 samples inside \|x\| ≤ 11, z 12.3–70).
- [ ] Van stays dry in the garage during rain.

```
Read PLAN.md sections 3 to 5 and "Phase 1". Execute 1.1 to 1.13, one commit each, without touching crates/bevy_atmos or adding crates.
Extend tests/surface_tests.rs with season, mud-over-snow, wetness and terrain-error tests before changing the sampling code.
Run the game, check every acceptance item, and report measured numbers, screenshots, and any TAA ghosting you see.
```

---

## Phase 2: Per-part physics, mass, suspension · `[Sonnet 5.6]`

**Files:** `parts/{spec,detach,bolts}.rs`, `vehicle/{mass,suspension,axle_visuals,cargo}.rs`, `fx/impact_audio.rs`, `assets/colliders.rs`, `core/layers.rs`.
**The chassis is already `RigidBody::Dynamic` with live mass, CoM and inertia. Do not rewrite the suspension.**

**2.1 One spec table.** `PART_SPECS: &[PartSpec { name, group: MassGroup, mass_kg, material, carry }]` replaces both `part_passport_mass` and `estimate_part_mass_kg` (they disagree on 40 of 45 shared parts; 126 of 171 parts default to 4 kg). Positions come from the part's mount transform plus collider centre, **not a table**: the old one has six parts on the wrong side. Design values in kg:

| Group | Values |
|---|---|
| Engine, Σ ≈ 160 | Block 56, CylinderHead 22, Crankshaft 17, Flywheel 13, IntakeExhaustManifold 10, Starter 6.5, Alternator 5, OilPan 4.5, WaterPump 3.2, Carburetor 3, RockerShaft 2.6, ValveCover 1.8, OilFilterHousing 1.6, Distributor 1.4, CoolingFan 1.2, AirFilter_Base 1.1, ConRod 0.9 ×4, IgnitionCoil 0.9, FuelPump 0.8, OilFilter_Cartridge 0.6, Piston 0.55 ×4, AirFilter_Lid 0.5, AirFilter_Element 0.4, HeadGasket 0.3, DistributorCap 0.25, V_Belt 0.15, FuelFilter 0.1, Dipstick 0.08, SparkPlug 0.07 ×4, DrainPlug 0.05, Rotor 0.05, Wingnut 0.03 |
| Cooling (not in the 160) | Radiator 11, hoses 0.6 each |
| Gearbox, Σ ≈ 32 | Case 14, CounterShaft 3.6, OutputShaft 2.4, InputShaft 1.9, TopCover 1.6, Gears 1.5 / 1.2 / 1.0 / 0.9 / Rev 0.9, FrontRetainer 0.9, synchros 0.7, bearings 0.5 |
| Driveline | TransferCase 28, Bellhousing 11, RearDriveshaft 11, Muffler 9.5, FrontDriveshaft 9, PressurePlate 5.5, HandbrakeDrum 4.5, Downpipe 4, Tailpipe 2.5, GearboxMount 2.2, ClutchDisc 1.2, ShiftLinkage 1.2, SlaveCylinder 0.9, levers 0.7, ClutchFork 0.6, ThrowoutBearing 0.5 |
| Chassis | Ladder 295, Axle_Front 82, Axle_Rear 78, springs 14 F / 15 R, tanks 16, SteeringBox 7, PintleHitch 4.5, Crossmember 4, TieRod 2.6, shocks 2.2, DragLink 1.8, tow hooks 1 |
| Wheels | Rim 13, tire 15, same for the spare |
| Body | Cargo door 32, front doors 24, rear doors 21, benches 24, front bumper 24, rear 20, battery 18.5, seats 17, Dashboard 14, Doghouse 10.5; small trim 0.1–3 by size |

`Part_Body_MainShell` is the **balancing value**: choose it so the full van with default fluids is **1,900 ± 10 kg**. The listed parts, 75 kg ballast and 53 kg of fluids sum to ~1,433 kg, so shell = 467 − small trim. It must land in **390–467**; if not, stop and report. Sum the engine by `group`, not by the `Part_UMZ417_` prefix, which also covers the radiator, hoses and bulbs.

**2.2 Mass system**
- Add `NoAutoMass`, `NoAutoCenterOfMass`, `NoAutoAngularInertia` to the root.
- Skip until `vehicle_ready`. Divide the CoM by the real sum, not the clamped mass.
- Recompute on `PartDetached`/`PartInstalled` at once, otherwise at 4 Hz.
- Oil leaves with the pan or block, coolant with the radiator (as spills, Phase 6).
- Add cargo mass (2.7) and the active order's payload.

**2.3 Suspension fixes** (keep all constants in the table)
- Contact velocity: `forces.velocity_at_point(p)` instead of `lin_vel + ang_vel.cross(p - veh_pos)`. The CoM is ~0.88 m above the origin, so roll and pitch slip are missing today.
- Keep `LinearDamping(0.08)` for now, but know that it adds up to 1.3 m/s² of drag at 60 km/h on top of the aero term.
- Anti-roll bar force is 0 when only one wheel of the axle is grounded.
- Missing `LeafSpring_<corner>`: rate ×0.15, wheel rides the bump stop. Missing `Shock_<corner>`: damping ×0.15.
- Add `TransformInterpolation` to the root.
- Extract `spring_force(compression, velocity, params) -> f32` as a pure `pub fn` for tests.

| Constant | Value |
|---|---|
| Step | 60 Hz fixed, Avian 6 substeps |
| Free length / travel / bump start | 0.500 / 0.240 / 0.204 m |
| Spring K front / rear | 34,500 / 28,500 N/m |
| Damping compression / rebound | 3,400 / 6,400 N·s/m |
| Bump stop | `e² × 165,000 × 14 + e × 165,000 × 0.45` |
| Anti-roll front / rear | 7,500 / 4,800 |
| Force clamp | 24,000 N, 26,000 with ARB |
| Rest compression (a result, not an input) | 0.146–0.159 m at 1,951 kg; expect ~0.142–0.155 at 1,900 |

Stability: `c·dt/m` is 0.21 at a corner. Keep it under 0.5 after any change. **Do not soften the front springs to exaggerate the engine lift:** rest compression would reach the bump stop.

**2.4 Axle visuals.** Axle roll and driveshaft tilt exist. Add: wheel tilt with axle roll; leaf springs bend between `Anchor_Spring_*`; shocks aim and stretch between `Anchor_Shock_*`; tie rod moves with the axle, drag link with the steering; driveshafts aim at `Anchor_Yoke_*` with slip-yoke length change and spin from `DrivetrainState` wheel speeds, not `sim.wheel_spin`.

**2.5 One detach path.** `detach_part()` replaces three copies in `inventory.rs`. It builds the collider from the `Col_*` hull with its local offset (fallback: mesh hull), sets `Mass`, `CenterOfMass`, Friction 0.85, Restitution 0.05, LinearDamping **0.2**, AngularDamping 0.8, `SweptCcd` for items under 1 kg, and `DropMaterial`. Tools use their own `Col_*` too: cuboids centred on base origins make them float now.

**2.6 No explosions.** A released part starts without `Vehicle` in its filters. Each fixed step, `shape_intersections` with a `Vehicle` mask, looking **only for `registry.root`** in the result (pick sensors share that layer). Once the root is absent for 3 steps, insert `ClearOfVehicle`. Clamp linear speed to 12 m/s for 0.5 s after release.

**2.7 Cargo bay.** Child colliders on `SimLayer::CargoBay`: floor, two sides, bulkhead, plus rear and cargo doors while closed. The placement ray also hits `CargoBay`. **Cargo lock:** an item resting inside the bay (relative speed < 0.05 m/s for 1 s) becomes a child of the root with its body removed (`CargoLocked`) and its mass joins 2.2. **Order matters:** first remove `RigidBody`, `Position`, `Rotation`, velocities and `Mass`; then set the local `Transform` and insert `ChildOf(root)`. The other way round Avian drops `ColliderOf`. Unlock on pickup, or when tilt > 25° and a bay door is open.

**2.8 Loose bolts.** At tightness 0 the bolt can be pulled: spawn a `LooseFastener` body from `FastenerLibrary` (cylinder collider, 0.008–0.12 kg, CCD) and set `occupied = false`. Any bolt of the same size fits. The hand holds up to 8 bolts of one size. Bodies sleep normally; never insert `SleepingDisabled` on items.

**2.9 Impact audio.** `CollisionEventsEnabled` on `PhysicalItem` bodies; read `CollisionStart` messages. They carry no impulse, so store last step's velocity: `impulse = mass × relative speed`. Ignore below 0.4 m/s; gain −24..−4 dB by log(impulse); 0.12 s cooldown per entity; max 6 per frame. Clips: steel clang (light, heavy), rubber thud, plastic clack, glass, wood, fabric. Remove `MetalDrop` from the button press.

**Acceptance**
- [ ] `mass_tests`: total 1,900 ± 10; engine group 160 ± 3; every GLB `Part_*` has a spec; removing the +X door moves the CoM to −X.
- [ ] `suspension_tests`: settles in 3 s, pitch and roll < 1°; engine group removed → front rises **0.020–0.030 m** (calculated today: 0.023, visible but subtle).
- [ ] In game: drop each heavy part from inside the van, no launch. A jerrycan rides in the bay over the hill without jitter.
- [ ] Each impact logs clip and gain: wrench → steel, tyre → rubber, canister → plastic. Owner confirms by ear.

```
Read PLAN.md sections 4 and 5 and "Phase 2". The chassis and suspension already work: apply 2.1 to 2.9 as edits, one commit each, and keep the listed constants.
Write tests/mass_tests.rs and tests/suspension_tests.rs against pure functions first, and stop if MainShell cannot balance the van to 1,900 kg within 390-467 kg.
Run the game, drop parts inside, on and outside the van, load the cargo bay and drive the hill, then report each acceptance item with numbers.
```

---

## Phase 3: Tires, punctures, jacks · `[Sonnet 5.6]`

**Files:** `vehicle/{tires,suspension,drivetrain,jacks,wheels}.rs`, `parts/detach.rs`.
Exists: `TireState`, Magic Formula with friction circle and relaxation, 4 substeps, 6 hazards, 3 jacks. Pressure already runs 0–2.2 bar.

| Task | Work |
|---|---|
| 3.1 Pull sign | Negate **both** the front and rear terms at the pull expression (`tire_physics.rs:464-465` before migration). A flat at x < 0 must pull toward −X. Fix the "+X" comment |
| 3.2 Rolling resistance | Today it is subtracted from the shared contact force, so the wheel speeds up and cancels it. Make it a **torque on the wheel**: `T = roll_res × r × tanh(ω / 1.0)`, subtracted **inside `net`** in `integrate_wheel_with_stiffness` (`net = drive − fx × r − T`). Never add it to `brake_torque`: that path skips the implicit denominator and multiplies the drag by up to 4. Pass only `fx` to the body. Then retune (0.014 base, mud term 260 N): the old values were set while it did nothing |
| 3.3 Airborne wheels | `heavy_air_spin` ignores brakes: add brake torque and drag 0.6 N·m·s/rad |
| 3.4 Parking | Brake and handbrake torque must work when not driving |
| 3.5 Tire required | A rim without its tire uses radius 0.2205 and μ × 0.45. Tires come off only when the wheel is off the van |
| 3.6 Installed check | Wear and punctures only on mounted wheels; update `TireState.installed` |
| 3.7 Flat look | Visual sink equals the physics radius loss (0.085 m at 0 bar; the mesh loses 0.032 now). Add a non-spinning squish parent: flatten the lower 30%, bulge width ×1.14 |
| 3.8 Lug rule | Replace the refusal below 0.14 m lift with a warning toast. Lugs always turn |
| 3.9 Axle drop | Wheel removed without support: normal spring path with radius **0.160**, thud, drum friction μ 0.5. Expect ~0.16 m drop. Delete the separate 95,000 N/m drum spring |
| 3.10 Jacks | Lift height relative to **the ground under the jack**, not world y = 0. Rotate the pump point by van yaw. Force acts at the jack's real position. Release if the pad drifts > 0.30 m. Ramp each pump over 0.3 s |
| 3.11 Jack stability | Handbrake off, or slope > 6°: the van can roll off the jack, with a warning first |
| 3.12 Spare swap | Use the normal install path. Now the rim stays a nested `Static` body with hidden lugs |
| 3.13 Compounds | Player can fit Summer, Winter, Studded or Chains (0D.6 items; place them in the garage until the 4.2 shop sells them) |
| 3.14 Hiss | Loop per leaking tire, gain follows pressure, emitted from the wheel |

| Constant | Value |
|---|---|
| Magic Formula B/C/E long. | 9.0 / 2.30 / 0.97 |
| Lateral | 6.5 / 2.10 / 0.95 |
| Relaxation length | 0.25 m, rate clamp 9–70 /s |
| μ | Asphalt 1.05, wet 0.78, dirt 0.72, grass 0.60, mud 0.42, packed snow 0.34, deep 0.26, ice 0.11 |
| Leak | Puncture 0.26 bar/s, blowout 0.45 |
| Bottle 2T | 0.28 m, 0.07 per pump, 24 kN, K 72,000, D 7,600 |
| Bottle 5T | 0.38 m, 0.075, 38 kN |
| Trolley | 0.46 m, 0.09, 48 kN, K 95,000, D 9,800 |

**Pitfalls:** keep the semi-implicit wheel step (`integrate_wheel_with_stiffness`); an explicit one rings at 60 Hz. At 0.14 m lift the wheel still touches the ground: gate on `grounded == false`.

**Acceptance** (`tires_tests.rs`, calling the real functions, not a copy)
- [ ] Flat FL pulls to −X; flat RR has the opposite sign to flat RL.
- Harness: headless, 1,900 kg, aero drag, **no `LinearDamping`**, compound multiplier 1.0.
- [ ] 300 N per wheel for 5 s from 8 m/s ends at 5.15 ± 0.25 m/s.
- [ ] 60→0 km/h, 2,600 N·m per wheel: asphalt 18–24 m, packed snow ≥ 45, ice ≥ 90. (In game, with Winter tires and damping, expect ~17.5 / 34.5 / 77: report, do not assert.)
- [ ] 0–40 km/h stays 4–7 s.
- [ ] In game: jack on the hill lifts correctly; wheel off without a jack drops the corner; handbrake holds a 12% slope.

```
Read PLAN.md sections 4 and 5 and "Phase 3". Write tests/tires_tests.rs for the pull sign, coast-down, braking distance and jack height first, and confirm the first two fail on the current code.
Execute 3.1 to 3.14, one commit each, keep the semi-implicit wheel step, and record every retuned constant in docs/physics-constants.md.
Run the game on flat ground, the hill and mud with each jack and a flat tire, and report before/after numbers.
```

---

## Phase 4: Cables, consumables, gearbox · `[Sonnet 5.6]`

**Files:** `vehicle/{wiring,gearbox,engine}.rs`, `parts/wear.rs`, `interact/raycast.rs`. Depends on 0C and R2.

**4.1 Cables.** 15 Verlet cables exist (gravity 5.8, damping 0.88, 4 iterations, slack 1.06–1.32). Changes:
- Step at a fixed 60 Hz accumulator, max 3 steps per frame.
- `HeldCable { cable, end }`: clicking a `Conn_*` grabs **that end only**. Other loose ends hang. (Now every loose cable flies to the camera.)
- Reach clamp 1.10 × rest length. The plug mesh follows the end.
- Reconnect by aiming at any compatible terminal. A wrong one is allowed and causes the matching fault.
- Endpoints follow the engine block shake.

**4.2 Consumables**
| Part | Life | Effect as condition falls |
|---|---|---|
| AirFilter_Element | 40 km dusty, 150 km clean | Torque ×(0.55 + 0.45c), richer |
| OilFilter_Cartridge | 120 km | Oil pressure ×(0.5 + 0.5c) |
| FuelFilter | 100 km | Torque limit above 2,500 rpm; stall < 0.05 |
| SparkPlug ×4 | 90 km | Misfire < 0.15: −25% torque per cylinder |
| DistributorRotor | 110 km | No start < 0.08 |
| V_Belt | 130 km | Slip squeal < 0.3; broken: no charge, no fan |

- Misfires and clogging must change **torque**. Now they only change displayed rpm.
- A socket accepts any part of the same `ConsumableKind`, not only the original entity. Spares from 0D.6 start at 1.0.
- **Shelf shop** (`world/orders.rs`, `interact/items.rs`): one display item per kind on `Garage_PartsShelf`. Aiming shows name and price; a click spends `money_uah` and spawns a real item with id `spawned:<kind>:<n>`; too little money gives a toast. Prices in UAH: plug 60, fuel filter 80, rotor 90, oil filter 120, air filter 180, V-belt 200, piston 350, con rod 400, tire 900, chains 600. Test: one purchase charges once and the balance never goes below 0.

**4.3 Gearbox**
- Internals come out **in the van** as soon as `TopCover` is off. The case cannot be removed while any internal is `installed`: they are flat siblings in the GLB and would float. Strip order: top cover, retainer, input shaft, synchros, gears, output shaft, counter shaft, bearings, case. The message lists what remains. Refit in reverse.
- Gate: gear *n* needs its shafts, bearings, gear and synchro at ≥ 0.15. 4th needs `Gear_4th`, `InputShaft`, `Synchro_3_4`. No `ThrowoutBearing`: clutch cannot disengage. No `TopCover`: oil spray, wear ×6. No `FrontRetainer`: input bearing wear ×4.
- **Grind** when `|ω_in − ω_out × ratio_new|` > `40 + 160 × synchro` rad/s: refuse the gear, −0.02 condition.
  - `ω_out` = mean driven wheel ω × 4.11 × `transfer_mul`.
  - New field `input_shaft_omega` = `ω_in`: pedal up → `engine_omega`; pedal down → stays at `ω_out × ratio_old`, decaying to 0 over 1 s in neutral.
  - Reverse has no synchro: use 0. Clutch **up**: limit 15 rad/s, so a rev-matched clutchless shift works.
- **Pop-out** below synchro 0.40: per second `p = 0.25 × (0.40 − c)/0.40 × (1 + 2·liftoff + 2·bump)`.
- Wear multiplier 1.8 applies only to clutchless shifts. Now it applies whenever the pedal is up.

**Acceptance**
- [ ] Unit tests for grind threshold, pop-out rate and each gear's gate.
- [ ] In game: remove and refit 1st gear, and 1st is unavailable without it.
- [ ] Swap an air filter end to end (wingnut, lid, element) and torque returns.
- [ ] Pull one plug wire: rough idle, 25% less torque, spark at the loose end.

```
Read PLAN.md sections 4 and 5 and "Phase 4". Execute 4.1, 4.2, 4.3 as separate commits; the cables and gear gating already exist, so extend them.
Make torque, not just displayed rpm, respond to misfires and clogging, and add unit tests for grind, pop-out and gear gating.
Play the full filter swap, gear removal and plug wire tests in the game and report what happened, including anything you could not reach with the crosshair.
```

---

## Phase 5: Hands, weight, backpack (`PhysicalInventoryPlugin`) · `[Sonnet 5.6]`

**Files:** `interact/{hands,items,storage,sockets,highlights}.rs`, `player/character.rs`.

| Task | Work |
|---|---|
| 5.1 Holding | Held item is shape-cast from the camera and pulled back, so it never passes through walls. Placement ghost uses real bounds and turns red when it overlaps |
| 5.2 Weight classes | One hand ≤ 8 kg. Two hands 8–60 kg: no sprint or jump, speed ×(1 − 0.55·kg/60), look ×0.6, no tool use. **Over 60 kg: drag only**, body stays Dynamic, 0.8 m/s |
| 5.3 Engine | Block (56 kg) can be lifted only when its mounts and the bellhousing bolts are off and every other `Part_UMZ417_*` is removed, except `Radiator`, `RadiatorHose_*`, `HeadlightBulb_*` and `FuelFilter`. All engine parts are flat siblings, so anything left would float. The message lists what remains |
| 5.4 Liquid weight | Mass = empty + litres × density (fuel 0.75, oil 0.88, coolant 1.06). Jerrycan empty 4.0 kg |
| 5.5 Wrench work | While turning, `Anchor_Head_*` snaps to the bolt axis (Bevy local **+Y** of the socket), swings ±35° and re-seats; bolt turns smoothly at 0.25 per stroke. Wrong size: slips, no turn |
| 5.6 Ratchet | Needs a socket fitted; a bare ratchet turns nothing. It counts as 13 mm now |
| 5.7 Toolbox | Aim at the lid: open or close. Aim at the body: pick up. Packing needs an open lid. Contents sit visibly in `Anchor_Slot_*` |
| 5.8 Backpack | Keep 12 kg / 14 L, no Medium or Heavy. Flap opens to pack and closes when worn. Contents in slots. Bolts pack in groups of 8 |
| 5.9 Phantoms | `ColliderDisabled` on stowed, worn and hung items |
| 5.10 Two hands | Holding a tool in the right hand and one bolt stack in the left is allowed |

**No list inventory.** The backpack tab in Phase 8 only shows what is physically inside.

**Acceptance**
- [ ] `parts_tests`: every weight class boundary; pack limits by kg, litres and size.
- [ ] In game: no item clips a wall; 13 mm wrench on a 17 mm bolt slips; a toolbox full of tools rides in the van; no crosshair hit on packed items.

```
Read PLAN.md sections 4 and 5 and "Phase 5". Execute 5.1 to 5.10, one commit each, using the Anchor_Grip, Anchor_Head and Anchor_Slot nodes from 0D.
Do not add any list-style inventory; storage must hold real entities, hidden or slotted, with ColliderDisabled.
Test every weight class and storage limit with unit tests, then strip and refit the engine by hand in the game and report where it felt stuck or unclear.
```

---

## Phase 6: Fluids (`FluidSystemPlugin`) · `[Sonnet 5.6]`

**Files:** `fluids/*`, `vehicle/engine.rs`. State, tanks, consumption, puddles and wiping exist.

| Task | Work |
|---|---|
| 6.1 Volume accounting | Leaks accumulate the real loss and give each droplet exactly that. Now a droplet carries at least 0.025 L, more than the engine loses. Test: total litres conserved to 0.001 |
| 6.2 Drain plug | At `Anchor_DrainPlug`; part and bolt from 0C. Needs the 17 mm wrench, or ratchet + 17 mm socket (M10); 19 mm slips. Flow `0.14 × sqrt(level)` L/s |
| 6.3 Pan | A full pan (9 L) overflows. Can be emptied into a waste drum. Visible level |
| 6.4 Dipstick | Pull it out; the mark shows the level. Remove the exact figure from the hover text |
| 6.5 Oil pressure | Target from level, filter, rpm and temperature. Below 0.5 bar over 1,200 rpm: damage 0.04/s. At 1.0: **seizure**. No oil at 3,000 rpm seizes in ~25 s. A seized crank does not turn. Repair: new pistons and rods |
| 6.6 Cooling | Cooling rises with rpm (fan) and airflow; thermostat opens 80–88 °C; ambient from `CabinClimate`, not a constant 22. Healthy engine parked at any rpm to 3,500: 78–95 °C. (Now it passes 105 at ~1,765 rpm.) |
| 6.7 Overheat | > 105 °C: boil-off 0.02 L/s per 5 °C, steam scaled to temperature, torque −20%. > 125 °C for 20 s: head gasket fails |
| 6.8 Leak sources | Missing cartridge, pan or hoses; loose hose clamps; loose radiator bolts (`Rad_`). Fuel leaks drain the tank that leaks, not always the left |
| 6.9 Pouring | `min(rate × dt, held, free space)`: jerrycan 0.85 L/s, jugs 0.45. Needs a tilted spout above the filler. Funnel widens the catch radius 0.04 → 0.12 m; without it 15% spills |
| 6.10 Fillers | Service points use anchors. Oil filler needs the doghouse open. Delete the duplicate floating fuel valve; keep `Part_Lever_FuelTankSelector` |
| 6.11 Puddles | Growth follows litres: `r = sqrt(V / (π × 0.002))`, max 0.68 m, 24 max, merge within 0.85. Roughness 0.045–0.075. μ × 0.6 for feet and tyres on oil |
| 6.12 Rag | Hold to wipe, 0.25 m/s of radius; collider matches the visible size. Rag gets dirty after 1.5 L; wring it over the drum |

**Acceptance**
- [ ] `fluids_tests`: conservation, pressure curve, seizure time, parked equilibrium at 730/2,500/3,500 rpm.
- [ ] In game: full oil change with pan, funnel and dipstick, floor stays clean; then once without the pan.

```
Read PLAN.md sections 4 and 5 and "Phase 6". Write tests/fluids_tests.rs for litre conservation, seizure and thermal equilibrium first, then execute 6.1 to 6.12, one commit each.
Use Anchor_* nodes for every service point and delete the duplicate fuel valve primitive.
Do a complete oil change, a coolant loss and a no-oil run in the game, and report timings, temperatures and total litres before and after.
```

---

## Phase 7: Character, cab, effects, audio · `[Sonnet 5.6]`

**Files:** `player/{controller,character,cab}.rs`, `vehicle/engine.rs`, `fx/{particles,audio}.rs`, `examples/synth_audio.rs`.

**Cab fixes**
| Task | Work |
|---|---|
| 7.1 Starter | Delete `|| sim.rpm > 210.0`: it starts any engine in 0.15 s. Crank torque falls to 0 at 220 rpm. Catch needs `cold_start_chance > 0.72` held for 0.6 s. System-level test |
| 7.2 Key | Off / ACC / Start, spring return: Start only while LMB or X is held. `handle_driving_inputs` is the only writer of `starter_cranking` |
| 7.3 Wipers | Flip the sweep sign: they move down off the glass now. Fit the one-piece glass. Modes Off, Intermittent (4 s), Slow (45/min), Fast (65/min) |
| 7.4 Needles | `rest × from_rotation_z(+lerp(−135°, +135°, norm))`. They turn the wrong way with five different zeros now. Rest at minimum with ignition off, except the speedo. Smooth 6 /s |
| 7.5 Latches | Check latches before the tight-bolt branch. Text says 6 bolts, not 4. A body click must close as well as open |
| 7.6 Clutch, choke | Clutch ramps over 0.25 s. Choke keys use `dt`. Choke changes idle rpm and mixture |

**Character**
- Hands reach real targets by two-bone IK: wheel rim anchors (wheel turns `steer × 4.2`), gear lever, clicked control, tool grip. Upper arm 0.30, forearm 0.27 m. Finger curl per grip type.
- Seated body yaw is locked to the van; legs follow the pedals.
- Crouch shrinks the collider and Tnua `float_height`, with a headroom check. Boots must meet the floor (they sink 0.12 m now).
- Update the rig **before** `TransformSystems::Propagate`. It lags one frame now.

**Effects**
- Exhaust at `Anchor_Exhaust_Tip`: white when cold, black with rich choke, blue when **burning oil** (worn or overfilled, not when low).
- Fade by a pool of 8 alpha-step materials per type, max 160 particles. No `bevy_hanabi`.
- Sparks at any live loose terminal, with a 40 ms light. Mud, snow, dust or water spray per wheel from slip and surface, all four wheels. Mud builds up on the lower body mask.

**Audio** (all APIs are in `bevy_kira_audio::prelude`)
- Channels by `add_audio_channel_with_track`, after `AudioPlugin`: `EngineChan` (filter, reverb), `SfxChan` (reverb), `AmbientChan`, `UiChan`. Keep the handles in a resource.
- Low-pass cutoff: 18,000 Hz outside, 900 closed cab, 4,000 with a door or the doghouse open. Tween 0.25 s.
- Reverb mix: 0.30 in the garage, 0.45 in the pit, 0 outside.
- Engine layers: idle (840 rpm), load (1,680), high (3,200), starter, gearbox whine by road speed, tyre roll by surface. Equal-power crossfade at 20 Hz. Misfire modulates the gain.
- **Do not add `SpatialAudioPlugin`:** it overwrites volume every frame and fights the crossfade. Compute distance gain and pan yourself.
- Move WAV synthesis to `examples/synth_audio.rs`, commit the WAVs, delete the runtime writer.

**Acceptance**
- [ ] At −6 °C without choke it does not start; with choke it catches in 1–3 s; warm in < 1 s.
- [ ] Wipers stay on the glass and needles rise clockwise (screenshots at 0, 50 and 100%).
- [ ] Hands stay on the rim through full lock. No boots through the pit floor.
- [ ] Logged cutoff reaches 900 Hz within 0.3 s of closing the last door and 4,000 Hz when one opens. Owner confirms by ear.
- [ ] Running the game writes nothing into `assets/`.

```
Read PLAN.md sections 4 and 5 and "Phase 7". Do 7.1 to 7.6 first, then character, effects and audio, one commit per bullet group.
Read examples/effects.rs and examples/reverb_channel.rs in the bevy_kira_audio-0.27.1 source before writing audio code, and do not add SpatialAudioPlugin or bevy_hanabi.
Test a cold start, wipers, gauges, full lock and the cab door in the game, and report with screenshots plus what you could not judge by ear.
```

---

## Phase 8: Native UI (`GameUiPlugin`) · `[Sonnet 5.6]`

**Files:** `ui/*`, `core/{state,i18n,settings}.rs`, `assets/i18n/{uk,en}.ron`. The old debug text bar is already gone.

**8.1 Base**
- States from §5.2. `LocKey` enum + two RON files; a test proves both have every key and that the fonts have every glyph. NotoSans lacks `→ ✓ ✕`: use icons.
- `HudModel` is filled once per frame; widgets only read it. No string matching on prompts.
- `UiScale` = window height / 720, clamp 0.9–1.65. Check 1280×720, 1920×1080, 2560×1440.

**Theme:** background `#14160F` at 92%, card `#1E2118`, border `#3A4030`, amber `#D9A441`, sage `#8FA574`, alert `#C8452F`, text `#E6E3D6`, muted `#9A9C8C`. Radius 2 px, spacing 8 px grid, 1 px borders, stamped-metal headers. NotoSans; NotoSansMono for numbers.

**8.2 Main menu.** The loaded world, camera orbiting (0, 1.1, 0) at 5.2 m, height 1.7, 6°/s, player hidden and input off. Buttons: Continue (disabled without a save), New Game (confirm if a save exists), Settings, Quit. Keyboard and gamepad focus.

**8.3 HUD**
- Reticle 4 px dot; ring when interactive.
- Hover card: name, condition bar, bolts `4/6`, tool icon and size, pressure, leak warning, up to 3 key hints.
- Compass on top: heading, order drop point, van, garage.
- Driving cluster: gear, km/h, rpm bar, 2WD/4WD/Low, tank L/R, lamps for handbrake, lights, wipers, oil, temperature, charge.
- Carry weight `12.4 / 60 kg`, amber over 30.

**8.4 Overlay** (`Tab` opens at the last tab, `Esc` at Settings; pauses the game)
| Tab | Content |
|---|---|
| Diagnostics | Van outline with coloured zones; Engine, Gearbox, Suspension, 4 tires + spare, Fluids, Battery; faults with a "why" line |
| Backpack & Hands | Slot view of the real contents, kg and litre bars, both hands |
| Map | **North (−Z) up, +X right.** Garage, roads, mud, hill, hazards seen, van, player, order circle. It is mirrored now: change **both** `map_px` closures (or merge them) |
| Manual | UMZ-417 assembly order from the interlock data, wrench chart, keybinds, tips |
| Settings | Graphics (SSAO, TAA, fog, shadows, FOV 60–100), audio sliders, mouse, language, time and weather presets, Save / Load, reset van |

**8.5 Settings** saved to `settings.ron` in `$XDG_DATA_HOME/bukhanka/` or `~/.local/share/bukhanka/` (`%APPDATA%\Bukhanka\` on Windows), applied at boot.

**Pitfalls:** any decorative node needs `Pickable::IGNORE`; set `GlobalZIndex` on every root; use `ui_widgets::{Button, Slider, Checkbox}`; restyle only on `Changed`, not every frame.

**Acceptance**
- [ ] Every button works by mouse and by keyboard at all three resolutions. Continue, Save and Load stay disabled until Phase 9.
- [ ] Opening the overlay stops the van, engine, order timer and clock.
- [ ] No English text in Ukrainian mode and the reverse (key-coverage test + screenshots of all tabs in both).
- [ ] Map and compass agree: drive toward +X and the marker moves right.

```
Read PLAN.md sections 4 and 5 and "Phase 8". Do 8.1 first with the i18n coverage test, then 8.2 to 8.5, one commit each; native bevy_ui only, no egui.
Replace all string parsing of InteractionTarget with the typed fields, and give every decorative node Pickable::IGNORE.
Screenshot the main menu, HUD and all five tabs in Ukrainian and English at 1280x720, 1920x1080 and 2560x1440, and report each acceptance item.
```

---

## Phase 9: Save/load and release readiness · `[Sonnet 5.6]`

**Files:** `save/{mod,dto,io}.rs`, `tests/save_tests.rs`. Needs frozen names (0D.9).

**9.1 Format.** RON, `SaveV1 { version: 1, saved_at, .. }`. Plain DTOs with `[f32; 3]` / `[f32; 4]`; do not enable `bevy/serialize`. **Never write an `Entity`.** IDs are GLB node names; spawned items get `spawned:<kind>:<n>`; gates, hooks and puddles get fixed string IDs.

| Block | Fields |
|---|---|
| parts | name → installed, `fitted_at` (mount name if not its own), condition, transform if loose, container + slot, cargo-locked local |
| mounts | mount name → id of the part or item fitted there |
| bolts | socket name → tightness, occupied |
| loose_fasteners | size, count, transform, container + slot |
| connectors | name → connected_to |
| items | id, kind, transform, litres, condition, compound, `fitted_at`, container + slot, worn, hung_on |
| hands | right item, left bolt stack |
| fluids | oil, coolant, fuel L/R, selector |
| puddles | kind, radius, aspect, position |
| tires | corner + spare → pressure, wear, punctured, compound |
| engine | temperature, battery, ignition, gear, drive mode, damage, seized |
| cab | switches, choke, hinges open, latches, window turns |
| jacks | id, corner, height, position |
| world | clock, weather, snow depth, van wetness, garage lights, gates |
| orders | money, counters, active order |
| player | position, yaw, pitch, in cab |
| van | position, rotation |

**9.2 Write.** Serialise on `IoTaskPool`: `slot.ron.tmp` → fsync → rename; keep the previous as `.bak`. Path: `$XDG_DATA_HOME` or `~/.local/share/bukhanka/`, `%APPDATA%\Bukhanka\` on Windows. Autosave every 120 s and on leaving the cab, not while something is held mid-turn. On quit, save synchronously.

**9.3 Load**
1. Only after `vehicle_ready && tools_ready`.
2. Pause physics; despawn loose spawned entities.
3. Apply parts → bolts → items → containers → fluids → van → player.
4. Zero all velocities; reset `DrivetrainState` and `SuspensionState`.
5. Raise the van 0.02 m. Keep the loading screen up and input off, **unpause** `Time<Virtual>` (no fixed step runs while it is paused), count 30 `FixedUpdate` ticks, then hide the screen and enable input.

Unknown names: warn and skip. Missing names: defaults. Broken file: try `.bak`, then show an error, and never delete it. Newer `version`: refuse with a message.

**9.4 Release readiness**
- `[profile.release] lto = "thin", codegen-units = 1, strip = true`.
- Profile with `RenderDiagnosticsPlugin`. Target **60 fps at 1080p on the RTX 4060 Laptop** in the garage and on the hill in rain; report the worst scene. Then test a lower preset.
- Gamepad and rebindable keys. Window modes. Panic hook writes a log next to the saves.
- Licence list for fonts and crates in the credits screen.
- Steam SDK integration is **not** in this plan: it needs a new crate and a Steamworks account. Ask the owner.

**Acceptance**
- [ ] Round trip test: build a state, save, load, compare every field.
- [ ] Test: truncated file falls back to `.bak`.
- [ ] In game: strip the engine halfway, pack the backpack, spill oil, flatten a tire, load the cargo bay, save, quit, continue. Everything is where it was and nothing jumps.
- [ ] Save under 2 MB, no visible hitch.

```
Read PLAN.md sections 4 and 5 and "Phase 9", and confirm the 0D name-freeze test passes before writing any save code.
Implement 9.1 to 9.3 with tests/save_tests.rs (round trip, missing name, unknown name, truncated file, newer version), then 9.4 without adding crates.
Run the half-stripped-engine save/quit/continue scenario in the game and report every difference, the file size and the measured fps.
```

---

## 7. Verification for the whole plan

1. After each phase: `cargo check --all-targets`, `cargo test --release`, the phase checklist, one game run from the repo root, a commit, and a tag `phase-<id>`.
2. After each Blender phase: contract tests, `tri_report`, renders in `docs/qa/<phase>/`.
3. End-to-end script after Phase 9: New Game → oil change → swap air filter → puncture and wheel change on the hill with a jack → load cargo → finish an order in the rain → save → quit → Continue.

## 8. Known risks
| Risk | Handling |
|---|---|
| No interior reference photos | Ask the owner before 0B |
| Steering box and drag link are on the passenger side | Mirrored in 0B.8; re-check every +X neighbour |
| Most numbers here are calculated, not measured in the game | Measure first, then change (rule 8) |
| Someone else saves the `.blend` | Check `is_dirty` and mtime before each phase |
| Moving the windscreen touches the dash, wipers and code offsets | Anchors first, one commit |
| ~351 holes on multi-shell meshes | Per-shell cuts, boss fallback, automatic test |
| Fixing rolling resistance changes the whole feel | Coast-down test and retune in one commit |
| Pick volumes move to the right place (X1) | Re-test every interaction: doors and doghouse will start to block the ray |
| Cargo in a moving dynamic body | Cargo lock (2.7) |
| 15 GB RAM and a 33 GB `target/` | One build at a time; `cargo clean` only if the owner agrees |

## 9. Parts without a usable collider (X4)
- **Engine:** AirFilter_Wingnut, Block, ConRod_1–4, Crankshaft, DistributorRotor, HeadGasket, HeadlightBulb_L/R, Piston_1–4, RadiatorHose_Lower/Upper, RockerShaft, SparkPlug_1–4, V_Belt
- **Drive:** Bearing_Front/Rear, ClutchFork, CounterShaft, Gear_1st/2nd/3rd/Reverse, Gearbox_4Spd, InputShaft, OutputShaft, ShiftLinkage, Synchro_1_2, Synchro_3_4, ThrowoutBearing
- **Body and cab:** MainShell (intended), Windshield_L/R, 5 needles, 3 pedals, Elec_IgnitionSwitch

## 10. Execution log
| Date | Task | Result | Deviations from plan |
|---|---|---|---|
| 2026-12-22 | 0A.1–0A.9 | Done. `phase0a/accept.py` all PASS on the saved .blend; 04 = 58,756 tris; 12 lib, 11 contract and 28 older tests pass; five doors, handles, wipers checked in the game. Renders: `docs/qa/0A/` | Phase R skipped, so the code is in `src/bukhanka`. Headless Blender scripts (`scripts/blender/phase0a/build.py`) instead of BlenderMCP. Exact surface normals instead of Weighted Normal |
| 2026-12-22 | 0A extra | `Part_Body_RadiatorShroud` split off (from 0B.5); mirrors and window cranks are children of the cab doors (from 0B.6); module 03 re-exported (levers and linkage moved); steering wheel .461 → .425 m; doorway colliders on `SimLayer::Doorway`; glass needs the screwdriver; a failed GLB is named on the loading screen | Side glass is L1–L4 and R1–R3. Hinge centres: cab z .707/1.185, cargo .760/1.228, rear .9615/1.734 |
| 2026-12-22 | 0A blueprint check | Main edges within .03 m | Over .03: nose just under the windscreen (.04), upper rear hinge stand-off (.086, vertical pin), rear quarter window in rear view (.063) and cab door seam in front view (.045) where blueprint views disagree, mirror arm foot (.08), headlight dish floor (.04), rear handles (.031), front bumper half-width (.07, kept from plan and photo) |
| 2026-12-22 | Open after 0A | For 0B/0C | Rear leaves clip above z 1.49 if both open in exact step (.25–19 % of travel); -X mirror 37 % visible to the driver; 8 seat bolts show under the front tubs; SteerCol_Dash and tank strap bolts not seated; dash overlaps the radiator; tanks overlap the ladder; rear shocks overlap the rear tyres; 01 at 113,158 tris; exhaust smoke starts at Blender (-.62, 2.22), the tailpipe ends at (-.76, 1.80) |
| 2026-12-22 | 0B.1–0B.12 + code | Done. `phase0b/accept.py` 265 PASS, 0 FAIL; 04 = 58,838 tris, 03 = 33,836; 29 lib, 16 contract and 28 older tests pass. Screenshots in game: glovebox opens toward the seats, table folds, pane moves 0.36 m. Renders: `docs/qa/0B/` | Headless scripts in `scripts/blender/phase0b/` (build from the finished 0A file). Dial faces 96–99 % visible from the eye (own bezel hides the rest). Table folds with −1.57 about +X (hangs behind the new partition). Glass travel is down and 40 mm outward. Table, partition and dash sizes are estimates from photos |
| 2026-12-22 | 0B moved origins | Needed for clearances | Besides seats, switch, choke, steering box and drag link: window cranks (x ±0.925 → ±0.904), transfer levers (≤7 mm), `Part_Elec_StarterRelay` (was floating; now on the radiator shroud), glovebox sockets, `Socket_Bolt_M6_Doghouse_06` (45 mm forward) |
| 2026-12-22 | 0B behaviour changes | | Smaller gear throws; 4WD lever now engages forward; gauge backlight dimmed; a partition stops the player and the crosshair between cargo bay and cab; new `MAT_Body_DashLight` (walls stay olive) |
| 2026-12-22 | Open after 0B | For 0C or later | Drag link cuts the FR tyre in 21 of 108 poses (0A link: 43); module 01 113k tris (limit 75k); lever boots do not follow the stems and the gear boot bolt tilts with the lever; handbrake into floor and latches into doghouse (both older than 0B); slivers of radiator from extreme head positions; driver seat clickable through a cab door from outside; `tests/sim_tests.rs` (Golf code) still does not compile; clicking the new parts by hand in game not tested |
| 2026-12-23 | 0C.1–0C.9 + code | Done. `phase0c/accept.py` 243 PASS, 0 FAIL on the saved .blend. Holes 356/356 (01 97, 02 106, 03 70, 04 74, 05 9) out of 368 sockets (8 U-bolts and 4 hose clamps get none); every head within 1 mm of its seat. Triangles: 01 113,170 → 69,962/75,000; 02 38,092 → 46,918/50,000; 03 33,836 → 38,894/42,000; 04 58,838 → 59,532/60,000; 05 4,520 → 5,076/6,000. 82 new `Col_*`; every `Part_*` but `MainShell` has one. 01–05 and `fasteners.glb` exported. 37 lib, 17 contract and 28 older tests pass; `cargo check --all-targets` has no warnings (only `sim_tests` fails, as before). `qa_shots` runs without errors or panics. Renders: `docs/qa/0C/` | Headless scripts in `scripts/blender/phase0c/` (build from `uaz452_master_pre0C.blend`). The plan expected 351 holes; the 0B file has more sockets. A hole costs 74–95 triangles, not 58. 04 was slimmed by 4,540 triangles (edge collapses only) to pay for its holes. Tank colliders match the tank meshes, not 0C.7's figures. Three sockets got a boss instead of a cut (both cabin lamps, `Dash_C`) |
| 2026-12-23 | 0C moved origins and geometry | Needed for clearances | Origins: only `Part_Susp_Shock_RL/RR` (∓.605, 1.240, .561) → (∓.562, 1.150, .676). New: `Part_Drive_Gear_4th` (0, −.531, .72), `Part_Wheel_Tire_Spare` (child of the spare rim). Largest socket moves: rear shocks up to 226 mm, drag link rear 141, `Manifold_03` 123, `MufHang_F` 116, `Bell_*` 41–58 (onto new ears), cabin lamp 78, spare bolts 30. Rear U-bolts 4 mm inboard (new tyre sidewall). Shallow oil-pan floor z .598 → .620 (front diff hit it at full bump). Diff cover domes narrowed; steering arm added on the front axle; drag link cranked; shift linkage re-routed on three floor lugs |
| 2026-12-23 | 0C behaviour changes | | Hand-written part sensors are gone: parts are picked by their `Col_*`. An open or missing drain plug leaks oil, a slack hose clamp or removed hose leaks coolant. The spare swap works and takes its tyre. A held part's own socket wins over overlapping ones. With empty hands a part whose bolts are all slack is picked instead of the bolt. Internals are not pickable while their covers are on. Pedals are targetable but stay on their brackets (the driving code would not notice one gone). Driveshaft joints follow the `Anchor_Yoke_*` |
| 2026-12-23 | Open after 0C | For 0D or later | Static parts against moving ones: front shock tubes meet the axle at full bump (less than before; shocks are not animated); rear shock uprights enter the frame rail when the rear axle rolls (about 1 cm with one wheel at bump, 3 cm with the wheels at opposite limits; clear with both at the same limit); full bump at .60 rad lock puts a front tyre ~6 mm into the shell (clear at .56); tie rod and drag link do not follow the axle. Block `Bellhousing_*` bolts still sit under the bellhousing flange, and the new `Bell_*` ears have no matching flange on the engine. Needles lie inside the dashboard proxy (not pickable); with a cover off, internals are pickable through side walls; the spare has no visible mount; `Dash_C`'s boss shows on the dash; 04 has 468 triangles spare. `phase0b/accept.py` on the 0C file: 252 PASS, 13 FAIL, all from holes (screw seats, triangle sub-limits), the slimmed shell and the new steering arm. Nothing was clicked by hand in the game; the jack, shock, spring, cap, filler and exhaust anchors are not read by code yet |
| 2026-12-23 | 0D.1–0D.9 + code | Done. `phase0d` `--accept` 107 PASS, 0 FAIL; 06 = 17,900 tris (504 of them colliders); 45 lib, 19 contract and 28 older tests pass; `phase0c/accept.py` still 243/0. Wrench jaws and socket bores raycast at 10.2/13.2/17.2/19.2 mm. Node names frozen in `docs/glb_names.txt`. Renders and game shots in `docs/qa/0D` | No part origin moved (lid and flap were already on their hinges). `Garage_PartsShelf` already existed, in `environment.rs`; the three spare tyres lie on the floor past it, as they do not fit between shelves. Wrench heads, sockets, container and bag interiors, jerrycan and jack rams were rebuilt. `Lamp_Wall_FluorescentT8` sits at (-3, 0, 1.05) in the .blend only |
| 2026-12-23 | 0D behaviour changes | | Jack ram rises by the full lift and the new sleeve by half. The foot pump is the GLB mesh. 13 new carryable items (`shelf_items.rs`), none of them fittable yet. Fluid surfaces follow the litres. The backpack starts at x -1.05 (was -1.38, inside the workbench leg, which pushed it into the pit) |
| 2026-12-23 | Open after 0D | For 4, 5 | The toolbox lid cannot be opened by clicking. `Col_Tool_Toolbox_Metal` and `Col_Item_Backpack_Canvas` are solid boxes, so they would block the ray to stowed items. Not every tool fits every slot, and the hammer head spans neighbouring lanes; item-to-item overlap in slots is unchecked. No code reads `Anchor_Grip/Head/Slot/Spout/Jack_Pad` yet. Spares cannot be installed or bought (Phase 4) |
| 2026-12-23 | 1.1–1.13 | Done, one commit each. Tests: 56 lib + 5 climate, 10 drivetrain, 4 engine start, 19 contract, 4 orders, 12 surface. Terrain mesh within 0.013 m of `terrain_height_at` over 2,000 points (was 0.30 m). At `time.speed` 6, +0.10 h took 60.00 s. In rain the van stays at 0.000 wetness in the garage and reaches 0.500 after 30 s outside. With one side's wheels in a rut the body rolls about 5° more than beside it. Fog off removes the haze. No shader or pipeline errors in the logs. Renders and game shots in `docs/qa/1` | Phase R has not run, so the code is in `src/bukhanka`. `looks/` is gitignored: `time.hour` was removed from the local file only. 1.6 also adds a finer grain octave; 1.7 maps the concrete by world position and replaces the old cracks. 1.8 re-unwraps the painted faces (the 0A box projection could not take a bake) and grows `04_body_bukhanka.glb` from 3.3 to 6.8 MB; clearcoat is uniform, so dirt is glossy, and the paint textures have no mips. 1.11 also starts the van at +12 °C with a clear windscreen. Tools added: `examples/qa_world.rs` (screenshots), `examples/qa_physics.rs` (measurements) |
| 2026-12-23 | Open after 1 | | **The local `looks/bukhanka_yard.txt`, rewritten at 03:02 (F9 Save or Ctrl+S), now wins at startup (1.2): hour 0 held, clock stopped, sky and sun off, so the yard is black until a preset is chosen.** It also has `rain.opacity` 0 (no streaks). TAA: with a still camera the rain streaks all but vanish (plain with TAA off), faint while turning; no trails seen on rain or smoke (single frames only). Exhaust smoke goes forward under the van (`effects.rs` uses `back()`, which is +Z), so it is hidden; the `_reversed_exhaust` shots have it flipped for that run only. The handbrake does nothing with nobody in the cab (task 3.4): the van rolls down the track, so `qa_physics` pins it. Brick is stretched on the side walls |
| 2026-12-23 | 2.1–2.9 | Done. Model: van 1,900.1 kg, CoM (−.008, .820, .155), engine group 160.2 kg; settles in 3 s at pitch .29°, roll .10°; engine out lifts the front .0223 m. In the game (`examples/qa_items.rs`): 64 releases of 16 heavy parts in the bay, in the cab, on the roof and beside: no launch (no rise; fastest 4.91 m/s, a fall; van at most .40 m/s, when the front axle came off). Jerrycan locked 1.37 s after release and moved .00001 m going over the hill (z 28 → 56 with a 7 m/s run-up). Sounds: 17 mm wrench → light clang −16.3 dB, tyre → thud −5.3 dB, coolant canister → clack −8.2 dB. Renders: `docs/qa/2/` | Phase R skipped: code in `src/bukhanka`, messages in `messages.rs`. `MainShell` 397 kg. Windscreen 11 kg, above the small-trim range. Tie rod follows the axle only. Tools get the parts' damping (.2 / .8). A wheel with its tyre comes off as one 28 kg body and thuds. Carry class goes by mass. Added two plates only loose things meet: a roof and a cab floor. Hose clamps and U-bolts stay captive; a slack bolt comes out on one more Shift-click with its wrench |
| 2026-12-23 | Open after 2 | For 3 or later | A new game has a 320 kg firewood order aboard, so the van weighs 2,220 kg. Full throttle on the ridge spins the wheels and the van rolls back: the tyre formula's force falls to nothing at large slip (older than Phase 2). With the throttle feathered from a standstill it still stalls near z 38; cause not traced. The drag link end moves ~12 cm while the knuckle, part of the axle mesh, stays put. A thing let go against a wall passes through walls until it is clear of the van. The steel jerrycan clangs, it does not clack. Suspension figures are from the model, not measured in the game. Impact sounds not yet judged by ear; pulling, fitting and picking up cargo are tested headless, not clicked by hand |
| 2026-12-23 | 3.1–3.14 | Done, one commit each, plus P3.0 (wheel step, air drag and pull made pure functions for the tests) and a P3.10 fix found in the game. `tests/tires_tests.rs` 16 pass; the pull sign and coast-down checks failed on the old code. Constants and before/after numbers from the running game in `docs/physics-constants.md`, screenshots in `docs/qa/3/` (`examples/qa_tyres.rs`) | Code stays in `src/bukhanka` (Phase R not run); jack code is the new `jacks.rs`. 3.2: mud drag is 150 N a wheel, not 260. A standstill hold was added (the slip model let a parked van creep) and the old viscous parked hold removed. 3.5: a tyre is levered off a loose wheel with Shift+E. 3.7: the tyre mesh is deformed in the non-spinning frame, no squish parent. 3.10: a stood jack is a fixed body tilted with the ground (the trolley jack was thrown off the ridge), and a jack out of reach of the van, as on the pit floor, refuses. 3.12–3.13: the five wheels are alike, so fitting another wheel or tyre exchanges the tyre's condition between them; chains are not drawn. 3.14: distance and pan computed by hand, no `SpatialAudioPlugin` |
| 2026-12-23 | Open after 3 | For 4 or later | A flat front tyre turns the van about 45° in 1.5 s at 8 m/s with hands off: the size of the pull is the old one, only its sign changed. With a rear tyre punctured the van stalled climbing out of the mud. The trolley jack's arm does not rise on screen. The hiss has not been judged by ear; wheel and tyre swaps, chains and the jacks have not been clicked by hand in the game |
| 2026-12-23 | 4.1 | Done (01cbf6b). In game (`examples/qa_cables.rs`): all 14 engine-bay terminals reachable with the doghouse off; lead 1 pulled gives 1 misfire and sparks, is dropped, picked up by its boot and pushed back, which gives 0 | One end of every wire stays on; the earth lug is bolted to the block. Compatible means the same kind (high tension, power, other); a socket takes one wire; a short is only a +/− cross through one cable. Reach and rest length come from the factory terminals. Only plug leads spark. A free end hangs no lower than a set height for its wire; it does not collide with the engine |
| 2026-12-23 | 4.2 | Done (8b68cac). In game (`examples/qa_parts.rs`) at 2000 rpm: air element at 20 % gives torque ×.640, none ×.550, new ×1.000; one plug lead off: 1 misfire, ×.750, rpm 730 → about 650–700, one spark. All 12 shelf items reachable; one click 850 → 670 ₴. Filter swap played through wingnut, lid, element and back | Dusty is dirt or grass with wetness under 0.5. Pistons and rods do not wear by distance. The open air element takes the crosshair over its housing (before, it could not be targeted at all). The wingnut still needs the 10 mm wrench before it turns by hand (R2.6 not run) |
| 2026-12-23 | 4.3 | Done. Tests: 108 lib + 5 climate, 10 drivetrain, 4 engine start, 19 contract, 4 mass, 4 orders, 12 surface, 6 suspension, 16 tires. In game (`examples/qa_gearbox.rs`): all 10 cover and retainer bolts reached from the cab; stripped to the bare case, case out, all 15 parts back, 1st engages; without `Gear_1st` the first E grinds and the second takes 2nd. Driven with the keys on flat ground: clutched 1→2→3, clutchless 2→3 after 2 s of coasting, clutchless 3→2 with a blip | Neutral keeps the lever's place; with the clutch up E/Q stop in neutral between gears, and a missing gear is passed by. A refused shift leaves neutral, not the old gear. Continuous wear is ×1.0 while driving in gear; ×1.8 applies to the 0.002 a clutchless shift costs. The front bearing got a wear rate (it had none). Bearings and shafts go back before what sits on them; gears and synchros may be left out. The case got a pick volume, on once it is bare (it could not be targeted). Gearbox parts win the crosshair over the bolts behind them once they can be pulled. The throwout bearing is not in the strip order and is targetable once the bellhousing and clutch are off |
| 2026-12-23 | Open after 4 | For 5 or later | The gearbox sits under the floor hump: in no view tried could its parts be seen; they are picked by the name under the crosshair (a removable hatch is Blender work). Grind on a mistimed shift and the gear jumping out are covered by tests but were not provoked while driving; oil spray with the cover off and the belt squeal were not judged by eye or ear. The service-part lives in km were not driven out in the game |
| 2026-12-23 | 5.1–5.10 | Done, one commit per task plus fixes found by review and in the game. Tests: 143 lib + 5 climate, 10 drivetrain, 4 engine start, 19 contract, 4 mass, 4 orders, 7 parts, 12 surface, 6 suspension, 16 tires. In game (`examples/qa_storage.rs`): a 13 mm wrench slips on a 17 mm bolt; a toolbox with 8 tools locks in the bay 1.2 s after release and moves 0.0000 m over a 10 s drive at up to 9.9 m/s; 0 of 120 views name a packed tool, lid open or shut; at a wall, head-on and 35° off it, jerrycan, trolley jack, rear driveshaft and cab door are held 2–23 mm short of its face, and nothing held or set down in the bay has its middle over the ceiling. In game (`examples/qa_engine.rs`): engine starts (730 rpm), 41 parts off including the block and bellhousing, all 41 refitted by the crosshair, 9 lead ends pushed back, engine starts again (679 rpm, because the probe left two dropped plugs lying; taking those two out and refitting them gives 730). The probe places the eye anywhere and writes bolt tightness once the crosshair reaches a bolt. Renders: `docs/qa/5/` | Weight slows by everything carried, only what is in the hands stops sprint and jump. Empty jugs: coolant .3, oil .4, drain pan 1.4 kg. A socket alone still turns a bolt. A bolt turns 280° over its travel; clamp and U-bolt meshes do not move. The block rule also wants the bellhousing bolts slack, not the pushrod-cover screws. Packing checks the thing's sides against the inside (toolbox .47×.23×.18, backpack .45×.33×.20); the toolbox has 4 lanes for long tools and 4 places in the tray; a worn backpack is not packed into. A part is refused while all of its covers are on. P2.7 fixed here: cargo is at rest by how far it moved, not by its reported speed |
| 2026-12-23 | Open after 5 | For 6 or later | The cab door (1.31 m) is taller than the bay (1.18 m) and pokes through its roof when set down upright. An unscrewed plug drops and can fall into the engine bay. A lead is pulled at one end only; wires stay in the air when their parts are gone. Clutch disc and plate are not in the block rule. The clutch fork (behind the release bearing) and slave cylinder (behind the downpipe) were not taken off in game. A dragged thing has no arm pose; the right arm does not follow the tool grip. Things in slots are not checked against each other. Nothing but sparks and a rough idle says which lead is off |
| 2026-12-23 | 6.1–6.12 | Done, one commit per task plus fixes found by review and in the game. Tests: 149 lib + 5 climate, 11 drivetrain, 4 engine start, 19 contract, 21 fluids, 4 mass, 4 orders, 7 parts, 12 surface, 6 suspension, 16 tires. In game (`examples/qa_fluids.rs`, renders in `docs/qa/6/`). Oil change: 4.8 L into the pan in 70.7 s, pan into the drum in 5.8 s, 5.0 L through the funnel in 11.2 s, no puddle; 95.400 L in all before and after. With no pan: 5.0 L in 74.1 s into one puddle of 5.000 L; the rag took 1.5 L and was wrung into the drum. Parked: 83.2 °C at 730 rpm, 84.2 at 2500, 84.5 at 3500. Upper hose off at 2500: 10.6 L gone in about 88 s, over 105 °C at about 70 s, gasket blown at 106 s; 10.046 L on the floor + 0.554 L steam. No oil at 3000: seized after 25.0 s, the starter turns nothing; new piston and rod and it runs | A dry engine ruins the piston and rod of cylinder 4 only (750 ₴), not all eight (3000 ₴ against 850 in the wallet). A head gasket spare was added (250 ₴); the plan gave no repair. The dipstick is drawn out with a click; marks at 3.5 and 5.5 L; the drain flow is by share of 5.5 L. "μ × 0.6" for feet is walking acceleration of 5.9 m/s². Ambient in the garage is 8 °C, so the engine cools to that. Aimed at a filler but off the neck, nothing is poured. With 24 puddles the smallest is folded into one of its own fluid. The waste drum is new, an open one |
| 2026-12-23 | Open after 6 | For 7 or later | The raised doghouse cover hangs in the way of the engine bay: the oil filler and dipstick are found from above with it open, and more easily with it taken off. Money comes only from driving, so a second seizure or blown gasket with too little left cannot be repaired. Not played by hand: fitting the new piston, rod and gasket; fuel and coolant pouring; walking and driving on oil. Oil on the dipstick is dark on a dark rod and hard to see; sounds not judged by ear. The diagnostics tab still shows exact litres |
| 2026-12-23 | 7.1–7.6, character, effects, audio | Done, one commit per task or bullet group plus fixes found by review and in the game; 7.4 needles were already done in 0B. Tests: 162 lib + 5 climate, 8 audio, 11 drivetrain, 6 effects, 14 engine start, 20 contract, 21 fluids, 4 mass, 4 orders, 7 parts, 12 surface, 6 suspension, 16 tires. In game (`examples/qa_cab.rs`, renders in `docs/qa/7/`): at −6 °C no start in 8 s with the choke in, 1.6–1.9 s with it out, warm 0.65 s; wipers on the glass and needles clockwise at 0, 50 and 100%; hands on the rim at ±0.56 rad; boots on the floor standing, crouched and in the pit; cutoff 900 and 4,000 Hz reached 0.25–0.27 s after the door or cover; a run writes nothing into `assets/` | A frozen start takes up to 1.9 s. The starter does not turn without a battery. The cover has 4 base bolts, not 6. A new game starts with the choke in. A click on an open door shuts it. Wiper direction was already right. Seated hips moved back (z 1.05 → 0.90) so the legs clear wheel, door and engine cover. Legs are 0.43 / 0.42 m. Hands slide on the rim past ~1.2 rad. The sump takes 6.5 L, so that it can be overfilled and burn oil. Clips are made by `examples/synth_audio.rs` and committed; no `SpatialAudioPlugin`, no `bevy_hanabi`. No `phase-7` tag, as no earlier phase was tagged |
| 2026-12-23 | Open after 7 | For 8 or later | Nothing was judged by ear: owner to confirm the muffling, reverb, engine layers, gear whine, road roll per surface, misfire and pan. Rain is not muffled in the cab. Smoke is plain translucent spheres; black is faint. At full lock one arm crosses the driver's view. The seated pose was checked from the eyes, above and outside the driver's door, not on every seat angle. Sparks were seen at the coil and distributor only |
| 2026-12-24 | 8.1–8.5 | Done, one commit per task, then review fixes (`P8 fix`) and a three-size test (`P8 test`). Tests: 182 lib + 8 audio, 5 climate, 11 drivetrain, 6 effects, 14 engine start, 21 fluids, 20 contract, 7 i18n, 4 mass, 4 orders, 7 parts, 12 settings, 2 state, 12 surface, 6 suspension, 16 tires = 337. In game (`examples/qa_ui.rs`, renders in `docs/qa/8/`): main menu, HUD and the five tabs in Ukrainian and English at 1280×720, 1920×1080 and 2560×1440. Acceptance: (1) at all three sizes the arrows reach every control, the pointer hits every control and the screen-changing buttons answer a click; what each other control does was checked by click at 1280×720 only; all input was synthesized; Continue is off without a `slot.ron`, Save and Load are off. (2) Under the overlay the clock and order timer stand still; van and engine run on the same paused clock (read in the code, not measured). (3) Key, glyph and no-literal tests plus the renders; the F9 editor (bevy_atmos) stays English. (4) The van moved (not driven) toward +X moves its map mark right; compass bearings are unit tested. Deviations: UI scale is the smaller of height/720 and width/1280 (height alone broke 4:3); the frost veil is under the HUD; the menu camera keeps inside \|x\| 3.7 (1.9 by the gate leaves) instead of the full 5.2 m circle; the body rig is despawned in the menu; texts are embedded from `assets/i18n` at build time; `HandsState.notify` stays in place of a `Toast` message; SSAO and fog in `settings.ron` are optional so the saved look holds; the settings tab has an added "as in the saved look" button; modules stay in `src/bukhanka` (Phase R not run) |
| 2026-12-24 | Open after 8 | For 9 or later | Nothing was played with a real mouse, keyboard or gamepad, nothing run on Windows, sound not listened to. One `qa_ui save` exit crashed (SIGSEGV) inside the NVIDIA driver while pipelines were still compiling; an earlier core dump has the same stack. The pad chord still opens the F9 editor over the menu and overlay (needs a change in `crates/bevy_atmos`). The engine sputters with the air element off although its comment says it breathes freely. Below about 1152×648 panels overflow. Continue only starts the game; Phase 9 loads the slot. Hazards seen on the map are not saved. Of the other probes only `qa_cab` was run since the UI change. The tools GLB failing alone was not tried |
| 2026-12-24 | 9.1–9.4 | Done. Saves: RON `SaveV1`, atomic write with `.bak`, autosave, quit save, Continue/Save/Load. Release: rebindable keys and a gamepad map, windowed/borderless and vsync, release profile, panic log, credits and licence file, a lower graphics choice. Gate: 413 tests; `cargo test --release` passed on the commit before the last one (`sim_tests` left out). In game: the half-stripped-engine save/quit/continue scenario (`examples/qa_save.rs`) leaves only small differences (some tools on the bench turn a few degrees, about 0.02 L of oil still drains, temperatures and timers move by the half second of settling); no body moved more than 2 cm; slot 85 KB, capture 0.2–0.5 ms, write 5 ms off the main thread, load 0.6–1.3 s, no longer frames around an autosave. Frame rate (release, 1920x1080, RTX 4060 Laptop): **60 fps is not reached in the garage at the usual graphics** (about 38), hill in rain 54–59; with lower graphics 65 or more in every measured scene. Renders in `docs/qa/9/` | The 0.02 m raise on load is not done (the van is placed as saved). `.bak` is rotated only from a readable save of this version; broken and newer files are moved aside; a lock file lets one run write. Avian's body size plugin is replaced by `body_metrics.rs` (recheck on an Avian upgrade). Light shaft steps 28 → 16. `strip = true` kept, so a release panic log has no function names. `scripts/release.sh` builds `target/dist` without home paths; a plain release build still has them. Licence file is `assets/THIRD_PARTY_LICENSES.txt`. Also fixed: G took a lying jack, loose bolts rolled for minutes, gate panel skew, Load asked nothing. The lamp hooks lost their rings at the owner's request. No new dependencies. Not tagged |
| 2026-12-24 | Open after 9 | For the owner | Decide: 60 fps in the garage (accept, lower graphics by default, or no light shafts); Steam SDK (needs a crate and a Steamworks account); SIGTERM/SIGHUP skip the quit save (needs a `ctrlc` dependency line); the game has no licence; no licence found for the AgX and Blender Filmic tables; KDE Wayland protocol headers say LGPL; origin of the first-imported models and `TEX_*` images; seven unused Golf GLBs still tracked. Not checked: a real gamepad, Windows, battery power, frame rate in a window, hand play of every saved state. `qa_ui save` can crash on exit inside the NVIDIA driver (seen since Phase 8) |
| 2026-12-24 | Cleanup before `main` | Golf 4 leftovers removed, `.gitignore` rewritten, everything merged into `main` and pushed (28f5ffa) | |
| 2026-12-24 | Fixes from the owner's play after 9 | Removed parts no longer act as fitted (wheel, levers, handbrake, pedals, lamps); a carried item no longer jitters; rear shocks can be taken from the pit; the drain plug comes out whole; the crosshair takes the frame by its shape, headlights and other lamps through the body boxes, and parts under the floor from below; some parts are also picked by their triangles; the frame lists what is still on it | Compile check only, on the owner's request: no tests run, nothing tried in the game, not committed |
| 2026-12-24 | Body hoist (new, asked by the owner) | A wall button left of the gates raises the body 1.5 m off the frame and lowers it (`src/bukhanka/body_lift.rs`). It asks for the steering column, the three gear and transfer levers and both radiator hoses to be off, the cab and cargo bay empty and nobody in the van; the button, the frame and the shell say so. Saved in the save file | Not in the plan: the body was fixed to the frame. No body mount bolts in the model, so none to undo. The radiator stays on the frame; wires that would cross the gap are hidden while the body is up; the van's mass is unchanged while it hangs. Compile check only, not committed |
| 2026-12-24 | Open after the hoist | For the owner to check in the game | The list above; whether the steering column can be taken off with the body down; how the raised body looks, with its doors, seats and lamps |
| 2026-12-24 | Old .blend files removed (owner) | `assets/models/uaz452_master.blend` is the one source file; it holds every object of all 13 GLBs (checked by name). Removed: the `_pre*` backups, `uaz453_master.blend`, `assets/uaz452_bukhanka.blend`; the `.blend1` autosaves went to the trash | The phase build scripts start from the `_pre*` files: bring one back first with `git show 28f5ffa:<path> > <path>` |
