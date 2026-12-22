---
name: golf4-azd-bevy
description: Modular VW Golf Mk4 (1J) 1.6 16V AZD + 02K gearbox 3D asset production rules for BlenderMCP exporting clean glTF/GLB assets to Bevy ECS.
---

# VW Golf Mk4 (1.6 16V AZD) -> Bevy Asset Spec

## 1. Blender -> Bevy Coordinate & Scale Rules
- Scale: 1 Blender unit = 1 meter. Always apply Scale (`1, 1, 1`) before export.
- Orientation in Blender: car/engine front faces `-Y`, up is `+Z`, right is `+X`.
- Export format: **glTF 2.0 Binary (`.glb`)** with `+Y Up` enabled (`export_yup=True`), which maps cleanly to Bevy's right-handed `Y-up, -Z forward` space.
- Export modular files into `assets/models/`:
  - `fasteners.glb` (reusable bolts/studs/clamps)
  - `engine_azd_block.glb`
  - `engine_azd_head_timing.glb`
  - `engine_azd_intake_exhaust.glb`
  - `gearbox_02k.glb`
  - `wiring_ecu.glb`
  - `chassis_golf4.glb`

## 2. Bevy ECS Naming & Hierarchy (CRITICAL)
Bevy reads Blender object names directly into `Name` components:
- Detachable parts: `Part_<Module>_<Name>` (separate mesh object, Origin/pivot at primary mounting face/axis).
- Bolt sockets: `Empty` objects named `Socket_Bolt_<Size>_<Part>_<Index>` (e.g., `Socket_Bolt_M8_OilPan_01`), oriented with `+Z` pointing outward along bolt extraction direction.
- Wiring sockets: `Empty` objects or rigid plug meshes named `Conn_<Target>` (e.g., `Conn_Coil_1`, `Conn_ECU_4MV`, `Conn_Throttle`).
- Wire harnesses: `Harness_<Name>` (Bezier Curves converted to low-poly tubular meshes).
- Physics colliders (Avian3D / Rapier): simple convex proxy meshes named `Col_<PartName>`, parented to their `Part_*` mesh.

## 3. Master Anchor
- `(0, 0, 0)` = center of the crankshaft rear flange (engine-to-02K-gearbox mating plane). All modules must align to this anchor.

## 4. Fasteners Library (`fasteners.glb`)
Create clean reusable bolt meshes at origin `(0, 0, 0)` with head base on `Z=0` and shank along `-Z`:
- `Bolt_M6_10mm`, `Bolt_M8_13mm`, `Bolt_M10_16mm`, `Bolt_M12_18mm`
- `Stud_M8_Exhaust`, `Bolt_Head_M9_Spline`, `Hose_Clamp_Standard`

## 5. 1:1 VW 1.6 16V AZD (EA111) Checklist
- Inline-4 aluminum block, cast aluminum oil pan, oil filter housing, crankshaft, 4 pistons/rods, flywheel + clutch.
- 16V DOHC head with integrated cam carrier valve cover (camshafts seated inside upper cover).
- Twin timing belt drive (+X side): main belt + secondary short belt linking exhaust & intake cams, tensioners, water pump, upper/lower covers.
- Ignition: **4 individual pencil ignition coils** directly in the cam carrier (NO distributor, NO single coil pack with spark plug wires).
- Crossflow layout: **REAR (+Y)** black plastic intake manifold, electronic throttle body, MAP sensor, EGR valve + metal pipe, fuel rail + 4 injectors, top cover with integrated airbox; **FRONT (-Y)** 4-into-1 exhaust manifold + pre-cat + O2 sensor.
- 5-speed **02K gearbox (ERT/DUU)** mated to rear flange (-X side), gearbox mount, drive shafts, shift linkage.
- **Magneti Marelli 4MV ECU**, battery + top fuse box, engine & power harnesses.

## 6. Materials (Bevy `StandardMaterial` Safe)
- Use ONLY `Principled BSDF` with flat values or baked image textures (Base Color, Metallic, Roughness, Normal).
- Do NOT rely on unbaked Blender procedural shader nodes (they do not export to Bevy glTF).

## 7. Mandatory QA Loop
After generating any module via BlenderMCP:
1. Render Front, Rear, 3/4 Isometric, and Wireframe views.
2. Verify proportions, mating alignment, zero unintended intersections, and flush bolt sockets.
3. Fix defects (up to 2 passes), apply transforms, export `.glb` to `assets/models/`, and list created `Part_*`, `Socket_Bolt_*`, and `Col_*` counts.
