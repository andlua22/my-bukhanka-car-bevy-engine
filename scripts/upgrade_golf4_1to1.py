"""
Upgrade 07_Chassis_Golf4 in assets/golf4_azd_scenes.blend to a crisp 1:1
2001 VW Golf IV (Typ 1J1) 1.6 16V AZD model and re-export assets/models/chassis_golf4.glb.

STRICT RULES:
- Preserves master anchor (0,0,0) = crankshaft rear flange, centerline X = +0.060.
- Does NOT touch engine/gearbox/wiring/fastener collections.
- Replaces obj.data in-place so all parent-child relationships, Socket_Bolt_* empties,
  and Col_* proxies remain 100% intact.
- Uses ONLY Bevy glTF-safe Principled BSDF materials.
"""

import math
import os
import bpy
import bmesh
from mathutils import Vector, Matrix, Euler

ROOT = "/home/andlua/golf4-azd-bevy"
BLEND_PATH = os.path.join(ROOT, "assets", "golf4_azd_scenes.blend")
OUT_GLB = os.path.join(ROOT, "assets", "models", "chassis_golf4.glb")
COL_NAME = "07_Chassis_Golf4"
CX = 0.060


# ── Material helpers (Bevy glTF-safe Principled BSDF) ────────────────────────
def get_or_create_mat(name, base_color, metallic=0.0, roughness=0.5, alpha=1.0, clearcoat=0.0, emissive=None, emissive_strength=0.0):
    mat = bpy.data.materials.get(name)
    if mat is None:
        mat = bpy.data.materials.new(name=name)
    mat.use_nodes = True
    nt = mat.node_tree
    nt.nodes.clear()
    out = nt.nodes.new("ShaderNodeOutputMaterial")
    bsdf = nt.nodes.new("ShaderNodeBsdfPrincipled")
    bsdf.inputs["Base Color"].default_value = (*base_color, 1.0)
    bsdf.inputs["Metallic"].default_value = metallic
    bsdf.inputs["Roughness"].default_value = roughness
    bsdf.inputs["Alpha"].default_value = alpha
    if "Coat Weight" in bsdf.inputs:
        bsdf.inputs["Coat Weight"].default_value = clearcoat
    if "Coat Roughness" in bsdf.inputs:
        bsdf.inputs["Coat Roughness"].default_value = 0.08
    if emissive is not None and "Emission Color" in bsdf.inputs:
        bsdf.inputs["Emission Color"].default_value = (*emissive, 1.0)
        bsdf.inputs["Emission Strength"].default_value = emissive_strength
    nt.links.new(bsdf.outputs["BSDF"], out.inputs["Surface"])
    return mat


def mat_slot_index(obj_or_mats, mat):
    """Ensure `mat` is in material list and return its index."""
    if hasattr(obj_or_mats, "data") and hasattr(obj_or_mats.data, "materials"):
        mats = obj_or_mats.data.materials
    else:
        mats = obj_or_mats
    for i, m in enumerate(mats):
        if m == mat:
            return i
    mats.append(mat)
    return len(mats) - 1


def ensure_uvs_box(bm):
    """Simple clean box UV projection for glTF NORMAL+TANGENT export."""
    uv_layer = bm.loops.layers.uv.verify()
    for f in bm.faces:
        n = f.normal
        ax, ay, az = abs(n.x), abs(n.y), abs(n.z)
        for loop in f.loops:
            co = loop.vert.co
            if az >= ax and az >= ay:
                loop[uv_layer].uv = (co.x * 1.2, co.y * 1.2)
            elif ax >= ay:
                loop[uv_layer].uv = (co.y * 1.2, co.z * 1.2)
            else:
                loop[uv_layer].uv = (co.x * 1.2, co.z * 1.2)


def add_box(bm, center, size, mat_idx, rot_euler=(0.0, 0.0, 0.0), bevel_amt=0.0):
    mat = Matrix.Translation(center) @ Euler(rot_euler, 'XYZ').to_matrix().to_4x4() @ Matrix.Diagonal((size[0], size[1], size[2], 1.0))
    ret = bmesh.ops.create_cube(bm, size=1.0, matrix=mat)
    verts = ret["verts"]
    faces = list({f for v in verts for f in v.link_faces})
    for f in faces:
        f.material_index = mat_idx
        f.smooth = bevel_amt > 0.0
    if bevel_amt > 0.0:
        edges = list({e for f in faces for e in f.edges})
        bmesh.ops.bevel(bm, geom=edges, offset=bevel_amt, segments=2, affect='EDGES', clamp_overlap=True)
        for f in bm.faces:
            if f.material_index == 0 and mat_idx != 0:
                pass
    return verts


def add_cyl(bm, center, radius, depth, segments, mat_idx, rot_euler=(0.0, 0.0, 0.0), smooth=True, cap=True):
    mat = Matrix.Translation(center) @ Euler(rot_euler, 'XYZ').to_matrix().to_4x4()
    ret = bmesh.ops.create_cone(
        bm, cap_ends=cap, cap_tris=False, segments=segments,
        radius1=radius, radius2=radius, depth=depth, matrix=mat
    )
    verts = ret["verts"]
    for v in verts:
        for f in v.link_faces:
            f.material_index = mat_idx
            f.smooth = smooth
    return verts


def add_torus(bm, center, major_r, minor_r, maj_seg, min_seg, mat_idx, rot_euler=(0.0, 0.0, 0.0)):
    rot = Euler(rot_euler, 'XYZ').to_matrix().to_4x4()
    xf = Matrix.Translation(center) @ rot
    rings = []
    for i in range(maj_seg):
        a = 2.0 * math.pi * i / maj_seg
        ca, sa = math.cos(a), math.sin(a)
        ring = []
        for j in range(min_seg):
            b = 2.0 * math.pi * j / min_seg
            cb, sb = math.cos(b), math.sin(b)
            r = major_r + minor_r * cb
            p = xf @ Vector((r * ca, r * sa, minor_r * sb))
            ring.append(bm.verts.new(p))
        rings.append(ring)
    for i in range(maj_seg):
        ni = (i + 1) % maj_seg
        for j in range(min_seg):
            nj = (j + 1) % min_seg
            f = bm.faces.new((rings[i][j], rings[ni][j], rings[ni][nj], rings[i][nj]))
            f.material_index = mat_idx
            f.smooth = True


def add_vw_badge(bm, center, radius, depth, chrome_idx, dark_idx, face_axis="-Y"):
    """Crisp 3D circular VW badge with ring + V and W relief bars."""
    if face_axis == "-Y":
        rot = (math.pi * 0.5, 0.0, 0.0)
        sign = -1.0
    else:
        rot = (-math.pi * 0.5, 0.0, 0.0)
        sign = 1.0
    cx, cy, cz = center
    # Dark backing disc
    add_cyl(bm, (cx, cy, cz), radius, depth, 24, dark_idx, rot_euler=rot, smooth=True)
    # Outer chrome torus ring
    add_torus(bm, (cx, cy + sign * depth * 0.52, cz), radius * 0.88, radius * 0.11, 24, 8, chrome_idx, rot_euler=rot)
    # V and W bars slightly proud of backing disc
    by = cy + sign * (depth * 0.58)
    bt = depth * 0.45
    bw = radius * 0.13
    # Upper V
    add_box(bm, (cx - radius * 0.22, by, cz + radius * 0.22), (bw, bt, radius * 0.72), chrome_idx, (0.0, -0.44, 0.0))
    add_box(bm, (cx + radius * 0.22, by, cz + radius * 0.22), (bw, bt, radius * 0.72), chrome_idx, (0.0, 0.44, 0.0))
    # Lower W
    add_box(bm, (cx - radius * 0.36, by, cz - radius * 0.18), (bw, bt, radius * 0.74), chrome_idx, (0.0, -0.44, 0.0))
    add_box(bm, (cx - radius * 0.08, by, cz - radius * 0.22), (bw, bt, radius * 0.44), chrome_idx, (0.0, 0.42, 0.0))
    add_box(bm, (cx + radius * 0.08, by, cz - radius * 0.22), (bw, bt, radius * 0.44), chrome_idx, (0.0, -0.42, 0.0))
    add_box(bm, (cx + radius * 0.36, by, cz - radius * 0.18), (bw, bt, radius * 0.74), chrome_idx, (0.0, 0.44, 0.0))


def add_license_plate_ua(bm, center, face_axis, white_idx, blue_idx, yellow_idx, black_idx):
    """Add 3D Ukrainian license plate 'AA 2001 MK' (520x110mm exact Euro/UA size)."""
    cx, cy, cz = center
    s = -1.0 if face_axis == "-Y" else 1.0
    pw, ph, pt = 0.520, 0.112, 0.012
    # Black holder frame
    add_box(bm, (cx, cy, cz), (pw + 0.022, pt, ph + 0.024), black_idx)
    # White reflective plate surface
    add_box(bm, (cx + 0.020 * (-s), cy + s * 0.005, cz), (pw - 0.044, 0.008, ph - 0.004), white_idx)
    # Left UA blue/yellow stripe (always on viewer's left!)
    left_x = cx + (pw * 0.5 - 0.024) * (s)  # when looking at -Y front, viewer's left is -X
    if face_axis == "-Y":
        left_x = cx - (pw * 0.5 - 0.024)
    else:
        left_x = cx + (pw * 0.5 - 0.024)
    add_box(bm, (left_x, cy + s * 0.006, cz + ph * 0.16), (0.044, 0.008, ph * 0.58), blue_idx)
    add_box(bm, (left_x, cy + s * 0.006, cz - ph * 0.25), (0.044, 0.008, ph * 0.24), yellow_idx)
    # Simple crisp 3D block glyphs for 'AA 2001 MK'
    glyph_y = cy + s * 0.010
    if face_axis == "-Y":
        offsets = [-0.155, -0.110, -0.045, -0.002, +0.041, +0.080, +0.145, +0.195]
    else:
        offsets = [+0.155, +0.110, +0.045, +0.002, -0.041, -0.080, -0.145, -0.195]
    # Draw crisp dark glyph strokes
    for idx, ox in enumerate(offsets):
        gx = cx + ox
        if idx in (0, 1):  # 'A'
            add_box(bm, (gx - 0.010 * (-s), glyph_y, cz), (0.007, 0.004, 0.058), black_idx, (0, 0.18, 0))
            add_box(bm, (gx + 0.010 * (-s), glyph_y, cz), (0.007, 0.004, 0.058), black_idx, (0, -0.18, 0))
            add_box(bm, (gx, glyph_y, cz - 0.004), (0.020, 0.004, 0.007), black_idx)
        elif idx == 2:  # '2'
            add_box(bm, (gx, glyph_y, cz + 0.024), (0.026, 0.004, 0.007), black_idx)
            add_box(bm, (gx, glyph_y, cz), (0.026, 0.004, 0.007), black_idx)
            add_box(bm, (gx, glyph_y, cz - 0.024), (0.026, 0.004, 0.007), black_idx)
            add_box(bm, (gx + 0.010 * (-s), glyph_y, cz + 0.012), (0.007, 0.004, 0.026), black_idx)
            add_box(bm, (gx - 0.010 * (-s), glyph_y, cz - 0.012), (0.007, 0.004, 0.026), black_idx)
        elif idx in (3, 4):  # '0'
            add_box(bm, (gx - 0.011, glyph_y, cz), (0.007, 0.004, 0.056), black_idx)
            add_box(bm, (gx + 0.011, glyph_y, cz), (0.007, 0.004, 0.056), black_idx)
            add_box(bm, (gx, glyph_y, cz + 0.024), (0.026, 0.004, 0.007), black_idx)
            add_box(bm, (gx, glyph_y, cz - 0.024), (0.026, 0.004, 0.007), black_idx)
        elif idx == 5:  # '1'
            add_box(bm, (gx, glyph_y, cz), (0.008, 0.004, 0.058), black_idx)
            add_box(bm, (gx, glyph_y, cz - 0.025), (0.022, 0.004, 0.006), black_idx)
        elif idx == 6:  # 'M'
            add_box(bm, (gx - 0.014, glyph_y, cz), (0.006, 0.004, 0.058), black_idx)
            add_box(bm, (gx + 0.014, glyph_y, cz), (0.006, 0.004, 0.058), black_idx)
            add_box(bm, (gx - 0.006, glyph_y, cz + 0.006), (0.006, 0.004, 0.036), black_idx, (0, -0.35, 0))
            add_box(bm, (gx + 0.006, glyph_y, cz + 0.006), (0.006, 0.004, 0.036), black_idx, (0, 0.35, 0))
        elif idx == 7:  # 'K'
            add_box(bm, (gx - 0.010 * (-s), glyph_y, cz), (0.007, 0.004, 0.058), black_idx)
            add_box(bm, (gx + 0.005 * (-s), glyph_y, cz + 0.012), (0.007, 0.004, 0.034), black_idx, (0, 0.52 * (-s), 0))
            add_box(bm, (gx + 0.005 * (-s), glyph_y, cz - 0.012), (0.007, 0.004, 0.034), black_idx, (0, -0.52 * (-s), 0))


def replace_mesh_from_bm(obj, bm):
    bm.normal_update()
    ensure_uvs_box(bm)
    mesh = obj.data
    bm.to_mesh(mesh)
    bm.free()
    mesh.update()


def new_part_obj(col, name, location, bm, mats, col_proxy_size=None, bolt_sockets=None):
    mesh = bpy.data.meshes.new(name)
    for m in mats:
        mesh.materials.append(m)
    bm.normal_update()
    ensure_uvs_box(bm)
    bm.to_mesh(mesh)
    bm.free()
    mesh.update()

    old = bpy.data.objects.get(name)
    if old is not None:
        old.data = mesh
        old.location = location
        old.rotation_euler = (0.0, 0.0, 0.0)
        old.scale = (1.0, 1.0, 1.0)
        obj = old
    else:
        obj = bpy.data.objects.new(name, mesh)
        obj.location = location
        col.objects.link(obj)

    if col_proxy_size is not None:
        cname = f"Col_{name[5:]}" if name.startswith("Part_") else f"Col_{name}"
        if bpy.data.objects.get(cname) is None:
            cm = bpy.data.meshes.new(cname)
            cbm = bmesh.new()
            bmesh.ops.create_cube(cbm, size=1.0, matrix=Matrix.Diagonal((*col_proxy_size, 1.0)))
            cbm.to_mesh(cm)
            cbm.free()
            cobj = bpy.data.objects.new(cname, cm)
            cobj.parent = obj
            col.objects.link(cobj)

    if bolt_sockets:
        for sname, spos, srot in bolt_sockets:
            if bpy.data.objects.get(sname) is None:
                em = bpy.data.objects.new(sname, None)
                em.empty_display_type = 'PLAIN_AXES'
                em.empty_display_size = 0.03
                em.location = spos
                em.rotation_euler = srot
                em.parent = obj
                col.objects.link(em)

    return obj


def main():
    bpy.ops.wm.open_mainfile(filepath=BLEND_PATH)
    col = bpy.data.collections.get(COL_NAME)
    if col is None:
        raise RuntimeError(f"Missing collection {COL_NAME}")

    # ── 1. Refined 2001 VW Golf Mk4 PBR Materials (Bevy glTF-safe) ───────────
    m_paint = get_or_create_mat("MAT_Golf4_Paint_JazzBlue", (0.026, 0.135, 0.440), metallic=0.65, roughness=0.18, clearcoat=1.0)
    m_trim = get_or_create_mat("MAT_Golf4_Trim_MatteBlack", (0.038, 0.040, 0.044), metallic=0.0, roughness=0.72)
    m_recess = get_or_create_mat("MAT_Golf4_DarkRecess", (0.018, 0.020, 0.024), metallic=0.0, roughness=0.85)
    m_glass = get_or_create_mat("MAT_Golf4_Glass_Tinted", (0.045, 0.068, 0.095), metallic=0.12, roughness=0.04, alpha=0.40, clearcoat=1.0)
    m_clear = get_or_create_mat("MAT_Golf4_Glass_ClearLens", (0.94, 0.96, 1.0), metallic=0.04, roughness=0.03, alpha=0.20, clearcoat=1.0)
    m_chrome = get_or_create_mat("MAT_Golf4_Chrome_Reflector", (0.93, 0.94, 0.97), metallic=1.0, roughness=0.06)
    m_alloy = get_or_create_mat("MAT_Golf4_Alloy_Silver", (0.76, 0.79, 0.84), metallic=0.52, roughness=0.25, clearcoat=0.4)
    m_disc = get_or_create_mat("MAT_Golf4_Brake_Disc", (0.56, 0.58, 0.62), metallic=0.82, roughness=0.32)
    m_caliper = get_or_create_mat("MAT_Golf4_Caliper_Red", (0.72, 0.075, 0.075), metallic=0.18, roughness=0.35, clearcoat=0.5)
    m_tire = get_or_create_mat("MAT_Golf4_Rubber_Tire", (0.045, 0.046, 0.050), metallic=0.0, roughness=0.86)
    m_interior = get_or_create_mat("MAT_Golf4_Interior_Charcoal", (0.068, 0.072, 0.080), metallic=0.0, roughness=0.82)
    m_tail_red = get_or_create_mat("MAT_Golf4_Taillight_Red", (0.62, 0.022, 0.022), metallic=0.05, roughness=0.10, clearcoat=0.9)
    m_amber = get_or_create_mat("MAT_Golf4_Turn_Amber", (0.86, 0.34, 0.02), metallic=0.04, roughness=0.14, clearcoat=0.7)
    m_rev_white = get_or_create_mat("MAT_Golf4_Reverse_White", (0.92, 0.92, 0.94), metallic=0.04, roughness=0.10, clearcoat=0.8)
    m_plate_w = get_or_create_mat("MAT_Golf4_Plate_White", (0.92, 0.93, 0.95), metallic=0.05, roughness=0.28)
    m_plate_b = get_or_create_mat("MAT_Golf4_Plate_BlueUA", (0.03, 0.24, 0.74), metallic=0.05, roughness=0.28)
    m_plate_y = get_or_create_mat("MAT_Golf4_Plate_YellowUA", (0.96, 0.78, 0.05), metallic=0.05, roughness=0.28)
    m_dash_blue = get_or_create_mat("MAT_Golf4_Dash_BlueGlow", (0.12, 0.34, 0.95), metallic=0.0, roughness=0.2, emissive=(0.18, 0.46, 1.0), emissive_strength=2.8)
    m_dash_red = get_or_create_mat("MAT_Golf4_Dash_RedNeedle", (0.95, 0.14, 0.10), metallic=0.0, roughness=0.2, emissive=(1.0, 0.16, 0.10), emissive_strength=2.6)

    # ── 2. Part_Golf4_Bumper_F (JazzBlue + black Stoßleiste + 3-slot grille + AA 2001 MK) ──
    bumper_f = bpy.data.objects["Part_Golf4_Bumper_F"]
    bm = bmesh.new()
    bm.from_mesh(bumper_f.data)
    ip = mat_slot_index(bumper_f, m_paint)
    it = mat_slot_index(bumper_f, m_trim)
    ir = mat_slot_index(bumper_f, m_recess)
    iw = mat_slot_index(bumper_f, m_plate_w)
    ib = mat_slot_index(bumper_f, m_plate_b)
    iy = mat_slot_index(bumper_f, m_plate_y)
    # Reassign bumper skin zones by world Z (origin Z = +0.060)
    for f in bm.faces:
        wz = f.calc_center_median().z + bumper_f.location.z
        wy = f.calc_center_median().y + bumper_f.location.y
        if wz < -0.145:
            f.material_index = it  # slim 65mm black chin lip
        elif 0.072 <= wz <= 0.124 and wy < -0.35:
            f.material_index = it  # raised black Stoßleiste rub strip
        elif wz < 0.072 and f.normal.y < -0.55 and wz > -0.145:
            f.material_index = ip  # body-colored painted bumper face
        else:
            f.material_index = ip
    # Sculpted wraparound black Stoßleiste strip
    add_box(bm, (0.0, -0.095, 0.042), (1.56, 0.042, 0.046), it, bevel_amt=0.008)
    # Lower 3-section Mk4 air intakes (local Z ~ -0.145 -> world Z ~ -0.085)
    add_box(bm, (0.0, -0.072, -0.135), (0.76, 0.045, 0.095), ir)   # center intake recess
    add_box(bm, (-0.54, -0.055, -0.135), (0.28, 0.045, 0.088), ir) # left intake recess
    add_box(bm, (0.54, -0.055, -0.135), (0.28, 0.045, 0.088), ir)  # right intake recess
    for sz in (-0.155, -0.118):
        add_box(bm, (0.0, -0.084, sz), (0.75, 0.022, 0.012), it)
        add_box(bm, (-0.54, -0.068, sz), (0.27, 0.022, 0.012), it)
        add_box(bm, (0.54, -0.068, sz), (0.27, 0.022, 0.012), it)
    # Body-colored divider pillars between center & side intakes
    add_box(bm, (-0.39, -0.076, -0.135), (0.042, 0.055, 0.112), ip)
    add_box(bm, (0.39, -0.076, -0.135), (0.042, 0.055, 0.112), ip)
    # Front chin spoiler lip (65mm)
    add_box(bm, (0.0, -0.040, -0.215), (1.58, 0.14, 0.046), it, bevel_amt=0.008)
    # Front UA license plate 'AA 2001 MK'
    add_license_plate_ua(bm, (0.0, -0.118, -0.032), "-Y", iw, ib, iy, it)
    replace_mesh_from_bm(bumper_f, bm)

    # ── 3. Part_Golf4_Hood (remove stray glass faces, add dark under-hood liner) ──
    hood = bpy.data.objects["Part_Golf4_Hood"]
    bm = bmesh.new()
    bm.from_mesh(hood.data)
    ip = mat_slot_index(hood, m_paint)
    it = mat_slot_index(hood, m_trim)
    for f in bm.faces:
        f.material_index = ip
    # Dark acoustic insulation liner slightly under the hood center
    add_box(bm, (0.0, -0.58, -0.155), (1.06, 0.68, 0.016), it, rot_euler=(0.14, 0.0, 0.0))
    replace_mesh_from_bm(hood, bm)

    # ── 4. Part_Golf4_Grille (full 2-slat VW Mk4 grille + solid backing + 3D VW emblem) ──
    grille = bpy.data.objects["Part_Golf4_Grille"]
    grille.data.materials.clear()
    bm = bmesh.new()
    ip = mat_slot_index(grille, m_paint)
    ir = mat_slot_index(grille, m_recess)
    ic = mat_slot_index(grille, m_chrome)
    it = mat_slot_index(grille, m_trim)
    # Solid dark radiator grille backing plate spanning full opening between headlights
    add_box(bm, (0.0, -0.012, -0.008), (0.710, 0.034, 0.146), ir)
    # Outer painted top/bottom/side surround frame
    add_box(bm, (0.0, -0.030, 0.062), (0.720, 0.036, 0.022), ip, bevel_amt=0.005)
    add_box(bm, (0.0, -0.030, -0.072), (0.720, 0.036, 0.022), ip, bevel_amt=0.005)
    add_box(bm, (-0.348, -0.028, -0.005), (0.026, 0.036, 0.142), ip)
    add_box(bm, (0.348, -0.028, -0.005), (0.026, 0.036, 0.142), ip)
    # Two signature horizontal VW Mk4 body-colored slats
    add_box(bm, (0.0, -0.032, 0.022), (0.692, 0.034, 0.022), ip, bevel_amt=0.005)
    add_box(bm, (0.0, -0.032, -0.028), (0.692, 0.034, 0.022), ip, bevel_amt=0.005)
    # 3D Chrome & black circular VW emblem (Ø112mm)
    add_vw_badge(bm, (0.0, -0.044, -0.003), 0.056, 0.020, ic, it, face_axis="-Y")
    replace_mesh_from_bm(grille, bm)

    # ── 5. Part_Golf4_Headlight_L / R (Crystal 4-reflector Valeo/Hella Mk4 units) ──
    for hname, side in [("Part_Golf4_Headlight_L", -1.0), ("Part_Golf4_Headlight_R", 1.0)]:
        hl = bpy.data.objects[hname]
        hl.data.materials.clear()
        bm = bmesh.new()
        ic = mat_slot_index(hl, m_chrome)
        it = mat_slot_index(hl, m_trim)
        ia = mat_slot_index(hl, m_amber)
        igl = mat_slot_index(hl, m_clear)
        ir = mat_slot_index(hl, m_recess)
        # Sculpted dark outer housing filling opening flush
        add_box(bm, (0.0, 0.015, -0.005), (0.365, 0.095, 0.148), it, bevel_amt=0.010)
        # Inner chrome surround bezel
        add_box(bm, (0.0, -0.012, -0.005), (0.340, 0.055, 0.126), ic)
        # Dark recessed interior cavity
        add_box(bm, (0.0, -0.018, -0.005), (0.322, 0.048, 0.112), ir)
        # Large outer H7 low-beam reflector + bulb cap
        ox = side * 0.072
        add_cyl(bm, (ox, -0.032, 0.006), 0.048, 0.034, 20, ic, rot_euler=(math.pi * 0.5, 0.0, 0.0))
        add_cyl(bm, (ox, -0.048, 0.006), 0.013, 0.018, 12, it, rot_euler=(math.pi * 0.5, 0.0, 0.0))
        # Inner H1 high-beam reflector
        ix = -side * 0.055
        add_cyl(bm, (ix, -0.032, 0.012), 0.040, 0.032, 18, ic, rot_euler=(math.pi * 0.5, 0.0, 0.0))
        add_cyl(bm, (ix, -0.047, 0.012), 0.010, 0.016, 12, it, rot_euler=(math.pi * 0.5, 0.0, 0.0))
        # Lower small round fog-light lens
        add_cyl(bm, (ox * 0.65, -0.036, -0.038), 0.018, 0.022, 14, ic, rot_euler=(math.pi * 0.5, 0.0, 0.0))
        # Inner amber turn signal dome
        add_cyl(bm, (-side * 0.122, -0.034, -0.024), 0.022, 0.026, 14, ia, rot_euler=(math.pi * 0.5, 0.0, 0.0))
        # Flush clear polycarbonate outer lens
        add_box(bm, (0.0, -0.052, -0.005), (0.352, 0.014, 0.136), igl, bevel_amt=0.005)
        replace_mesh_from_bm(hl, bm)

    # ── 6. 1:1 195/65 R15 Winter Wheels + 5-Double-Spoke Avus II Alloy + Disc & Red Caliper ──
    for wname, side, is_front in [
        ("Part_Golf4_Wheel_FL", -1.0, True),
        ("Part_Golf4_Wheel_FR", 1.0, True),
        ("Part_Golf4_Wheel_RL", -1.0, False),
        ("Part_Golf4_Wheel_RR", 1.0, False),
    ]:
        wobj = bpy.data.objects[wname]
        wobj.data.materials.clear()
        bm = bmesh.new()
        itire = mat_slot_index(wobj, m_tire)
        ial = mat_slot_index(wobj, m_alloy)
        idisc = mat_slot_index(wobj, m_disc)
        ical = mat_slot_index(wobj, m_caliper)
        irec = mat_slot_index(wobj, m_recess)
        ich = mat_slot_index(wobj, m_chrome)
        # Outer 195/65 R15 tire profile (OD = 0.634m -> R = 0.317m, width = 0.199m)
        add_torus(bm, (0.0, 0.0, 0.0), 0.252, 0.065, 36, 16, itire, rot_euler=(0.0, math.pi * 0.5, 0.0))
        # Flat winter tread crown ring
        add_cyl(bm, (0.0, 0.0, 0.0), 0.317, 0.155, 36, itire, rot_euler=(0.0, math.pi * 0.5, 0.0), cap=False)
        # Dark recessed inner barrel
        add_cyl(bm, (side * 0.01, 0.0, 0.0), 0.198, 0.175, 28, irec, rot_euler=(0.0, math.pi * 0.5, 0.0), cap=False)
        # Alloy outer rim lip ring
        add_torus(bm, (side * 0.072, 0.0, 0.0), 0.198, 0.016, 32, 10, ial, rot_euler=(0.0, math.pi * 0.5, 0.0))
        add_torus(bm, (-side * 0.068, 0.0, 0.0), 0.196, 0.012, 24, 8, ial, rot_euler=(0.0, math.pi * 0.5, 0.0))
        # Center lug hub & VW chrome center cap
        add_cyl(bm, (side * 0.048, 0.0, 0.0), 0.072, 0.042, 20, ial, rot_euler=(0.0, math.pi * 0.5, 0.0))
        add_cyl(bm, (side * 0.071, 0.0, 0.0), 0.032, 0.012, 18, ich, rot_euler=(0.0, math.pi * 0.5, 0.0))
        # 5 double spokes ("Avus II" VW Golf Mk4 15" styling)
        for i in range(5):
            ang = 2.0 * math.pi * i / 5.0
            for sub in (-0.11, 0.11):
                a = ang + sub
                sy = math.cos(a) * 0.125
                sz = math.sin(a) * 0.125
                add_box(bm, (side * 0.062, sy, sz), (0.024, 0.132, 0.024), ial, rot_euler=(a, 0.0, 0.0), bevel_amt=0.004)
        # 256mm front / 232mm rear brake disc + red caliper
        disc_r = 0.128 if is_front else 0.116
        add_cyl(bm, (-side * 0.008, 0.0, 0.0), disc_r, 0.022 if is_front else 0.012, 24, idisc, rot_euler=(0.0, math.pi * 0.5, 0.0))
        add_box(bm, (-side * 0.008, -disc_r * 0.82 if is_front else disc_r * 0.82, 0.038), (0.048, 0.068, 0.112), ical, bevel_amt=0.006)
        replace_mesh_from_bm(wobj, bm)

    # ── 7. Fenders: amber side-repeater indicator lenses ─────────────────────
    for fname, side in [("Part_Golf4_Fender_FL", -1.0), ("Part_Golf4_Fender_FR", 1.0)]:
        fobj = bpy.data.objects[fname]
        bm = bmesh.new()
        bm.from_mesh(fobj.data)
        ia = mat_slot_index(fobj, m_amber)
        it = mat_slot_index(fobj, m_trim)
        add_box(bm, (side * 0.132, 0.285, -0.055), (0.016, 0.068, 0.030), it)
        add_box(bm, (side * 0.138, 0.285, -0.055), (0.012, 0.058, 0.022), ia, bevel_amt=0.004)
        replace_mesh_from_bm(fobj, bm)

    # ── 8. Doors: loop Mk4 handles, side mirrors, black rub strips & interior cards ──
    for dname, side in [("Part_Golf4_Door_FL", -1.0), ("Part_Golf4_Door_FR", 1.0)]:
        dobj = bpy.data.objects[dname]
        bm = bmesh.new()
        bm.from_mesh(dobj.data)
        ip = mat_slot_index(dobj, m_paint)
        it = mat_slot_index(dobj, m_trim)
        ich = mat_slot_index(dobj, m_chrome)
        iint = mat_slot_index(dobj, m_interior)
        # Black Seitenleiste side rub strip
        add_box(bm, (side * 0.095, 0.56, -0.17), (0.026, 1.06, 0.044), it, bevel_amt=0.006)
        # Iconic loop-style Golf Mk4 pull handle (Bügelgriff)
        add_box(bm, (side * 0.094, 0.94, 0.175), (0.022, 0.165, 0.042), it, bevel_amt=0.005)
        add_box(bm, (side * 0.114, 0.94, 0.175), (0.022, 0.140, 0.026), ip, bevel_amt=0.005)
        # Aerodynamic Golf Mk4 side mirror (black base + JazzBlue shell + mirror glass)
        add_box(bm, (side * 0.088, 0.14, 0.30), (0.090, 0.110, 0.075), it)
        add_box(bm, (side * 0.195, 0.15, 0.32), (0.145, 0.105, 0.105), ip, bevel_amt=0.018)
        add_box(bm, (side * 0.195, 0.204, 0.32), (0.128, 0.012, 0.088), ich)
        # Interior door card + armrest
        add_box(bm, (-side * 0.02, 0.56, -0.05), (0.045, 1.02, 0.52), iint)
        add_box(bm, (-side * 0.055, 0.62, 0.02), (0.055, 0.42, 0.065), it, bevel_amt=0.008)
        replace_mesh_from_bm(dobj, bm)

    # ── 9. Windshield: fix stray blue faces -> matte black ceramic frit border + rearview mirror ──
    ws = bpy.data.objects["Part_Golf4_Windshield"]
    bm = bmesh.new()
    bm.from_mesh(ws.data)
    igl = mat_slot_index(ws, m_glass)
    it = mat_slot_index(ws, m_trim)
    for f in bm.faces:
        if f.material_index == 0:
            f.material_index = it
        else:
            f.material_index = igl
    # Interior rearview mirror attached to top center
    add_box(bm, (0.0, 0.20, 0.10), (0.025, 0.065, 0.025), it)
    add_box(bm, (0.0, 0.22, 0.065), (0.195, 0.032, 0.062), it, bevel_amt=0.006)
    replace_mesh_from_bm(ws, bm)

    # ── 10. Taillights: exact 1J6 945 095/096 layered red / amber / reverse-white layout ──
    for tname, side in [("Part_Golf4_Taillight_L", -1.0), ("Part_Golf4_Taillight_R", 1.0)]:
        tobj = bpy.data.objects[tname]
        tobj.data.materials.clear()
        bm = bmesh.new()
        ired = mat_slot_index(tobj, m_tail_red)
        iamb = mat_slot_index(tobj, m_amber)
        irev = mat_slot_index(tobj, m_rev_white)
        it = mat_slot_index(tobj, m_trim)
        # Black wraparound housing base
        add_box(bm, (side * 0.02, -0.02, 0.0), (0.310, 0.110, 0.280), it, bevel_amt=0.012)
        # Top brake red band
        add_box(bm, (side * 0.02, 0.036, 0.095), (0.292, 0.032, 0.082), ired, bevel_amt=0.006)
        # Middle amber/smoked horizontal indicator band
        add_box(bm, (side * 0.02, 0.036, 0.022), (0.292, 0.032, 0.062), iamb, bevel_amt=0.006)
        # Lower outer red tail/fog block
        add_box(bm, (side * 0.072, 0.036, -0.068), (0.188, 0.032, 0.106), ired, bevel_amt=0.006)
        # Lower inner crisp white reverse light square
        add_box(bm, (-side * 0.072, 0.036, -0.068), (0.102, 0.032, 0.106), irev, bevel_amt=0.006)
        replace_mesh_from_bm(tobj, bm)

    # ── 11. Tailgate: 3D VW badge, grab handle, GOLF/1.6 chrome badges & rear wiper ──
    tg = bpy.data.objects["Part_Golf4_Tailgate"]
    bm = bmesh.new()
    bm.from_mesh(tg.data)
    ich = mat_slot_index(tg, m_chrome)
    it = mat_slot_index(tg, m_trim)
    # 3D rear VW emblem
    add_vw_badge(bm, (0.0, 0.505, -0.505), 0.054, 0.018, ich, it, face_axis="+Y")
    # Recessed grab handle below emblem
    add_box(bm, (0.0, 0.512, -0.618), (0.145, 0.024, 0.036), it, bevel_amt=0.005)
    # Chrome "GOLF" & "1.6" emblem bars
    add_box(bm, (-0.34, 0.512, -0.505), (0.135, 0.012, 0.022), ich)
    add_box(bm, (0.36, 0.512, -0.505), (0.078, 0.012, 0.022), ich)
    # Parked rear windshield wiper arm & blade
    add_cyl(bm, (0.0, 0.455, -0.402), 0.020, 0.030, 12, it, rot_euler=(math.pi * 0.5, 0.0, 0.0))
    add_box(bm, (-0.175, 0.452, -0.375), (0.350, 0.018, 0.018), it, rot_euler=(0.0, -0.14, 0.0))
    replace_mesh_from_bm(tg, bm)

    # ── 12. Rear Bumper: JazzBlue + black rub strips + lower valence + rear AA 2001 MK plate ──
    bumper_r = bpy.data.objects["Part_Golf4_Bumper_R"]
    bm = bmesh.new()
    bm.from_mesh(bumper_r.data)
    ip = mat_slot_index(bumper_r, m_paint)
    it = mat_slot_index(bumper_r, m_trim)
    iw = mat_slot_index(bumper_r, m_plate_w)
    ib = mat_slot_index(bumper_r, m_plate_b)
    iy = mat_slot_index(bumper_r, m_plate_y)
    for f in bm.faces:
        wz = f.calc_center_median().z + bumper_r.location.z
        if wz < -0.12:
            f.material_index = it
        elif 0.095 <= wz <= 0.145:
            f.material_index = it
        else:
            f.material_index = ip
    # Wraparound rear rub strip
    add_box(bm, (0.0, 0.068, 0.048), (1.58, 0.034, 0.042), it, bevel_amt=0.008)
    # Rear UA license plate 'AA 2001 MK'
    add_license_plate_ua(bm, (0.0, 0.088, -0.042), "+Y", iw, ib, iy, it)
    replace_mesh_from_bm(bumper_r, bm)

    # ── 13. Unibody: 1:1 3D Golf Mk4 dashboard, glowing indigo gauge cluster, console, antenna & twin exhaust ──
    uni = bpy.data.objects["Part_Golf4_Unibody"]
    bm = bmesh.new()
    bm.from_mesh(uni.data)
    it = mat_slot_index(uni, m_trim)
    iint = mat_slot_index(uni, m_interior)
    idb = mat_slot_index(uni, m_dash_blue)
    idr = mat_slot_index(uni, m_dash_red)
    ich = mat_slot_index(uni, m_chrome)
    irec = mat_slot_index(uni, m_recess)
    # Roof bee-sting whip antenna (rear center)
    add_box(bm, (0.0, 2.48, 1.115), (0.038, 0.072, 0.036), it, bevel_amt=0.006)
    add_cyl(bm, (0.0, 2.57, 1.245), 0.006, 0.30, 8, it, rot_euler=(-0.58, 0.0, 0.0))
    # Black cowl rain-tray panel at base of windshield
    add_box(bm, (0.0, 0.50, 0.618), (1.36, 0.19, 0.038), it)
    # Left rear twin downturned OEM 1.6 16V exhaust tailpipes
    for ex in (-0.48, -0.41):
        add_cyl(bm, (ex, 3.30, -0.185), 0.026, 0.24, 14, ich, rot_euler=(math.pi * 0.5 + 0.16, 0.0, 0.0))
        add_cyl(bm, (ex, 3.41, -0.205), 0.021, 0.04, 12, irec, rot_euler=(math.pi * 0.5 + 0.16, 0.0, 0.0))
    # Full 3D Golf Mk4 dashboard (Armaturenbrett) — center X = 0.0 in Unibody local space (world X = +0.060)
    add_box(bm, (0.0, 0.72, 0.44), (1.34, 0.42, 0.30), iint, bevel_amt=0.025)
    # Rounded instrument binnacle hood (driver left side = -0.37 local X)
    add_box(bm, (-0.37, 0.73, 0.60), (0.38, 0.26, 0.12), iint, bevel_amt=0.020)
    # Glowing indigo-blue Golf Mk4 tachometer & speedometer dials!
    add_cyl(bm, (-0.46, 0.855, 0.575), 0.062, 0.014, 24, idb, rot_euler=(math.pi * 0.5, 0.0, 0.0))
    add_cyl(bm, (-0.28, 0.855, 0.575), 0.062, 0.014, 24, idb, rot_euler=(math.pi * 0.5, 0.0, 0.0))
    # Red gauge needles & central MFA display strip
    add_box(bm, (-0.46, 0.864, 0.578), (0.008, 0.006, 0.048), idr, rot_euler=(0.0, 0.65, 0.0))
    add_box(bm, (-0.28, 0.864, 0.578), (0.008, 0.006, 0.048), idr, rot_euler=(0.0, -0.55, 0.0))
    add_box(bm, (-0.37, 0.858, 0.575), (0.055, 0.012, 0.072), idr)
    # Center console tunnel (Climatronic + radio + hazard button)
    add_box(bm, (0.0, 0.96, 0.16), (0.28, 0.62, 0.30), iint, bevel_amt=0.015)
    add_box(bm, (0.0, 0.895, 0.45), (0.22, 0.04, 0.055), idb)   # blue radio/climatronic screen
    add_box(bm, (0.0, 0.898, 0.525), (0.032, 0.024, 0.026), idr) # iconic red triangle hazard button
    # Steering column shroud
    add_cyl(bm, (-0.37, 0.92, 0.47), 0.052, 0.24, 16, it, rot_euler=(1.22, 0.0, 0.0))
    # Footwell pedals (clutch, brake, throttle)
    for px, pw in [(-0.49, 0.055), (-0.37, 0.072), (-0.26, 0.044)]:
        add_box(bm, (px, 0.60, 0.12), (pw, 0.024, 0.095), it, rot_euler=(-0.45, 0.0, 0.0))
    replace_mesh_from_bm(uni, bm)

    # ── 14. 5 NEW Animated Cockpit & Exterior Parts ──────────────────────────
    # (1) 3-spoke VW Mk4 Steering Wheel (driver left = world X = 0.060 - 0.37 = -0.310)
    bm_sw = bmesh.new()
    add_torus(bm_sw, (0.0, 0.0, 0.0), 0.180, 0.019, 32, 12, 0)  # rim (trim black)
    add_cyl(bm_sw, (0.0, 0.0, -0.01), 0.074, 0.046, 20, 0)       # airbag pad
    add_box(bm_sw, (0.0, 0.0, -0.006), (0.355, 0.040, 0.028), 0) # horizontal spokes
    add_box(bm_sw, (0.0, -0.088, -0.006), (0.044, 0.165, 0.028), 0) # bottom vertical spoke
    add_cyl(bm_sw, (0.0, 0.0, 0.016), 0.028, 0.008, 16, 1)       # chrome VW center cap
    sw_obj = new_part_obj(
        col, "Part_Golf4_SteeringWheel",
        location=(-0.310, 1.035, 0.515),
        bm=bm_sw,
        mats=[m_trim, m_chrome],
        col_proxy_size=(0.38, 0.12, 0.38),
        bolt_sockets=[("Socket_Bolt_M12_SteerWheel_01", (0.0, 0.0, 0.015), (0.0, 0.0, 0.0))],
    )
    sw_obj.rotation_euler = (-1.22, 0.0, 0.0)

    # (2) 02K 5-Speed Gear Stick
    bm_gs = bmesh.new()
    add_cyl(bm_gs, (0.0, 0.0, 0.045), 0.058, 0.09, 14, 0)   # leather boot
    add_cyl(bm_gs, (0.0, 0.0, 0.145), 0.011, 0.14, 12, 1)   # chrome shaft
    add_cyl(bm_gs, (0.0, 0.0, 0.228), 0.028, 0.046, 16, 0)  # round Golf Mk4 knob
    add_cyl(bm_gs, (0.0, 0.0, 0.252), 0.017, 0.006, 14, 2)  # blue shift diagram cap
    new_part_obj(
        col, "Part_Golf4_GearStick",
        location=(0.060, 0.980, 0.255),
        bm=bm_gs,
        mats=[m_trim, m_chrome, m_dash_blue],
        col_proxy_size=(0.10, 0.10, 0.26),
    )

    # (3) Handbrake lever
    bm_hb = bmesh.new()
    add_box(bm_hb, (0.0, 0.11, 0.03), (0.038, 0.24, 0.038), 0, rot_euler=(0.16, 0.0, 0.0), bevel_amt=0.006)
    add_cyl(bm_hb, (0.0, 0.235, 0.052), 0.011, 0.024, 10, 1, rot_euler=(math.pi * 0.5, 0.0, 0.0))
    new_part_obj(
        col, "Part_Golf4_Handbrake",
        location=(0.060, 1.240, 0.245),
        bm=bm_hb,
        mats=[m_trim, m_chrome],
        col_proxy_size=(0.06, 0.26, 0.08),
    )

    # (4) & (5) Left/Right Windshield Wiper Arms + Blades
    for wname, wx, blen, sname in [
        ("Part_Golf4_Wiper_L", -0.340, 0.50, "Socket_Bolt_M8_WiperL_01"),
        ("Part_Golf4_Wiper_R", +0.160, 0.46, "Socket_Bolt_M8_WiperR_01"),
    ]:
        bm_w = bmesh.new()
        add_cyl(bm_w, (0.0, 0.0, 0.012), 0.018, 0.024, 12, 0)
        add_box(bm_w, (blen * 0.36, 0.04, 0.016), (blen * 0.72, 0.018, 0.016), 0, rot_euler=(0.0, 0.0, 0.12))
        add_box(bm_w, (blen * 0.52, 0.075, 0.014), (blen, 0.014, 0.018), 0, rot_euler=(0.0, 0.0, 0.10))
        new_part_obj(
            col, wname,
            location=(wx, 0.535, 0.642),
            bm=bm_w,
            mats=[m_trim],
            col_proxy_size=(blen, 0.12, 0.04),
            bolt_sockets=[(sname, (0.0, 0.0, 0.022), (0.0, 0.0, 0.0))],
        )

    # ── 15. Ensure clean scale=(1,1,1) & save .blend + export chassis_golf4.glb ──
    bpy.ops.object.select_all(action='DESELECT')
    parts_count = 0
    for o in col.objects:
        o.select_set(True)
        if o.type == 'MESH' and o.name.startswith("Part_"):
            parts_count += 1
        if o.name.startswith("Socket_Bolt_"):
            o.empty_display_size = 0.03

    bpy.ops.wm.save_as_mainfile(filepath=BLEND_PATH)
    bpy.ops.export_scene.gltf(
        filepath=OUT_GLB,
        export_format='GLB',
        use_selection=True,
        export_yup=True,
        export_apply=True,
        export_texcoords=True,
        export_normals=True,
        export_tangents=True,
        export_materials='EXPORT',
    )
    print(f"SUCCESS: Upgraded 07_Chassis_Golf4 ({parts_count} Part_Golf4_* objects) -> {OUT_GLB} ({os.path.getsize(OUT_GLB)} bytes)")


if __name__ == "__main__":
    main()
