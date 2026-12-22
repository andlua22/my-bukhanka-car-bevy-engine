"""0B.1-0B.4 and 0B.12: dashboard with textured gauges, needles, real glovebox, moved controls, ignition socket.

Also clears the 0A leftover: nothing of the dash reaches into Part_UMZ417_Radiator any more (the panel arches over it
and the hidden lower box became a heater box on the passenger side)."""
import itertools
import math
import os

import bmesh
import bpy
from mathutils import Matrix, Vector

from common import add_socket, bolt_mesh  # noqa: F401
from uaz_body import Mesh, rounded, triangulate
from uaz_tools import anchor, bvh, move, new_part, remove, world

HERE = os.path.dirname(os.path.abspath(__file__))
GREY, BLK, HNG, CHR = 'MAT_Body_DashGrey', 'MAT_Body_BlackTrim', 'MAT_Body_HingeDark', 'MAT_Body_Chrome'
RED, CAVITY = 'MAT_Body_Needle_Red', 'MAT_Body_Hardboard'
GLASS = 'MAT_Gauge_Glass'
# the painted dash of reference photos 01 / 02; MAT_Body_DashGrey stays olive for the doors and the shell
DASH, DASH_RGB = 'MAT_Body_DashLight', (.42, .44, .42, 1)

# gauges: dial centre x, z (= needle origin), bezel outer and inner radius
GAUGES = {'speed': (.600, 1.280, .063, .053), 'temp': (.705, 1.285, .037, .0305), 'oil': (.495, 1.285, .037, .0305),
          'amp': (.785, 1.275, .037, .0305), 'fuel': (.415, 1.275, .037, .0305)}
NEEDLE = {'speed': 'Speed', 'temp': 'Temp', 'oil': 'Oil', 'amp': 'Amp', 'fuel': 'Fuel'}
Y_DIAL, Y_NEEDLE, Y_GLASS = -1.753, -1.750, -1.7459
Y_FACE, Y_IN, Y_BACK = -1.758, -1.768, -1.858  # panel front, inner side of the sheet, open edge under the cowl

# radiator cover: x ends and closed (y, z) section, from the face bottom to the shroud top (z 1.170).
# The -X end stops short of the glovebox lid (from x -.255), where the face itself reaches down past the shroud.
COVER_X = (-.252, .31)
COVER = ((-1.764, 1.1712), (-1.693, 1.1712), (-1.693, 1.1724), (-1.758, 1.189), (-1.764, 1.1905))
# under it, over the whole slot: a skirt just behind the face plane (so the lid still swings) from the face bottom
# down past the front edge of the shroud flange (y -1.757, z 1.141); outboard of |x| .36 the face itself is that low
SKIRT_X, SKIRT_Y, SKIRT_Z = (.215, .26, .32, .36), (-1.765, -1.7582), 1.135

# glovebox: clear opening, sheet thickness, deepest back wall
GX0, GX1, GZ0, GZ1 = -.730, -.270, 1.160, 1.290
WALL, Y_DEEP = .003, Y_FACE - .180
LID_ORIGIN = (-.505, -1.762, 1.158)
# hinge bosses on the inner side of the lid: socket x, socket (y, z) on the boss top, boss depth under it
# (boss underside 5 mm above the hinge axis: the edge of the tub floor passes below it while the lid swings)
BOSS_X, BOSS_Y, BOSS_Z, BOSS_H = {'L': -.715, 'R': -.295}, -1.765, 1.174, .011
# ignition bolt from the key (x, z): 55 mm away, outside its 45 mm pick sphere, down and towards the driver's side.
# Not straight down: the radiator shroud rim (top z 1.170) would stand in front of it.
IGN_OFF = (.039, -.039)


# ------------------------------------------------------------------ helpers
def lerp_table(t, x):
    """Piecewise linear through [(x, v...)], clamped."""
    if x <= t[0][0]:
        return t[0][1:]
    for a, b in zip(t, t[1:]):
        if x <= b[0]:
            f = (x - a[0]) / (b[0] - a[0])
            return tuple(p + (q - p) * f for p, q in zip(a[1:], b[1:]))
    return t[-1][1:]


class Solid:
    """One closed manifold solid: faces may be wound any way, normals are made consistent at the end."""

    def __init__(self):
        self.bm, self.at = bmesh.new(), {}

    def v(self, co):
        k = tuple(round(c, 5) for c in co)
        if k not in self.at:
            self.at[k] = self.bm.verts.new(co)
        return self.at[k]

    def f(self, pts):
        vs = list(dict.fromkeys(self.v(p) for p in pts))
        if len(vs) > 2 and not self.bm.faces.get(vs):
            self.bm.faces.new(vs)

    def fill(self, outer, holes, place):
        """Triangulate a flat polygon with holes given in 2D; `place` maps (a, b) to 3D."""
        P, T = triangulate(outer, holes, (), 0.0)
        for t in T:
            self.f([place(P[i].x, P[i].y) for i in t])

    def loft(self, rings, caps=True):
        for a, b in zip(rings, rings[1:]):
            for i in range(len(a)):
                j = (i + 1) % len(a)
                self.f((a[i], a[j], b[j], b[i]))
        if caps:
            for r in (rings[0], rings[-1]):
                self.f(r) if len(r) < 5 else self.cap(r)

    def cap(self, ring):
        """Triangulate a planar ring (any orientation)."""
        r = [Vector(p) for p in ring]
        n = sum((r[i - 1].cross(r[i]) for i in range(len(r))), Vector())
        k = max(range(3), key=lambda i: abs(n[i]))
        a, b = [(1, 2), (0, 2), (0, 1)][k]
        flat = {(round(p[a], 5), round(p[b], 5)): p for p in r}
        P, T = triangulate([(p[a], p[b]) for p in r], (), (), 0.0)
        for t in T:
            self.f([flat[(round(P[i].x, 5), round(P[i].y, 5))] for i in t])

    def into(self, m, mat, M=None):
        m.add_bm(self.bm, mat, M)


def disc(m, c, r, y0, y1, seg, mat, face_mat=None, uv_r=None):
    """Closed thin disc in the XZ plane, `y1` towards the driver. face_mat + uv_r: textured front face."""
    cx, cz = c
    ring = lambda y: [m.vert((cx + r * math.cos(2 * math.pi * i / seg), y, cz + r * math.sin(2 * math.pi * i / seg)))
                      for i in range(seg)]
    a, b = ring(y0), ring(y1)
    for i in range(seg):
        j = (i + 1) % seg
        m.face([a[i], b[i], b[j], a[j]], mat)
    for i in range(1, seg - 1):
        m.face([a[0], a[i], a[i + 1]], mat)
        f = [b[0], b[i + 1], b[i]]
        # seen from the driver (looking -Y) his right is -X: u grows towards -X so the numerals read correctly
        uv = [(.5 - (m.v[k].x - cx) / (2 * uv_r), .5 + (m.v[k].z - cz) / (2 * uv_r)) for k in f] if uv_r else None
        m.face(f, face_mat or mat, uv)


def pull_clear(p, c, skin, clear=.001):
    """Move `p` in the dash plane towards `c` until the A-pillar lining leaves it `clear` of air."""
    p, d = Vector(p), Vector((c[0], p[1], c[1])) - Vector(p)
    d.normalize()
    for _ in range(80):
        q, n, _, _ = skin.find_nearest(p)
        if (p - q).dot(n) >= clear or (p - q).length > .02:
            break
        p += d * .0005
    return p


def bezel(m, c, r_out, r_in, skin, seg=16):
    """Hollow ring, 4 * seg faces: black outer slope, inner wall and back, a 1 mm chrome edge on the crest."""
    cx, cz = c
    rings = [[m.vert(pull_clear((cx + r * math.cos(2 * math.pi * i / seg), y, cz + r * math.sin(2 * math.pi * i / seg)), c, skin))
              for i in range(seg)] for r, y in ((r_out, -1.7555), (r_in + .0035, -1.743), (r_in + .0025, -1.743),
                                                (r_in, -1.7555))]
    for k, mat in enumerate((BLK, CHR, BLK, BLK)):
        a, b = rings[k], rings[(k + 1) % 4]
        for i in range(seg):
            j = (i + 1) % seg
            m.face([a[i], b[i], b[j], a[j]], mat)


# ------------------------------------------------------------------ materials
def dash_material():
    mat = bpy.data.materials.get(DASH) or bpy.data.materials.new(DASH)
    mat.use_nodes = True
    bsdf = next(n for n in mat.node_tree.nodes if n.type == 'BSDF_PRINCIPLED')
    bsdf.inputs['Base Color'].default_value = DASH_RGB
    bsdf.inputs['Roughness'].default_value = .42
    bsdf.inputs['Metallic'].default_value = 0.0
    mat.diffuse_color = DASH_RGB


def gauge_materials():
    for name in GAUGES:
        img = bpy.data.images.get('TEX_Gauge_' + name)
        if img is None:
            img = bpy.data.images.load(os.path.join(HERE, 'textures', f'gauge_{name}.png'))
            img.name = 'TEX_Gauge_' + name
            img.pack()
            img.filepath = bpy.path.relpath(img.filepath)  # packed; keep the source path relative to the .blend
        mat = bpy.data.materials.get('MAT_Gauge_' + name) or bpy.data.materials.new('MAT_Gauge_' + name)
        mat.use_nodes = True
        nt = mat.node_tree
        bsdf = next(n for n in nt.nodes if n.type == 'BSDF_PRINCIPLED')
        tex = next((n for n in nt.nodes if n.type == 'TEX_IMAGE'), None) or nt.nodes.new('ShaderNodeTexImage')
        tex.image, tex.extension = img, 'EXTEND'
        nt.links.new(tex.outputs['Color'], bsdf.inputs['Base Color'])
        bsdf.inputs['Roughness'].default_value = .6
        bsdf.inputs['Metallic'].default_value = 0.0
    g = bpy.data.materials.get(GLASS) or bpy.data.materials.new(GLASS)
    g.use_nodes = True
    bsdf = next(n for n in g.node_tree.nodes if n.type == 'BSDF_PRINCIPLED')
    bsdf.inputs['Base Color'].default_value = (.01, .012, .014, 1)  # dark: a pale tint veils the dial under the cab lamps
    bsdf.inputs['Roughness'].default_value = .05
    bsdf.inputs['Alpha'].default_value = .06
    g.surface_render_method = 'BLENDED'
    g.use_backface_culling = True


# ------------------------------------------------------------------ dashboard
def kept_shells(o, m):
    """Crash pad, defroster slots, heater grille bars and warning lamps of the 0A dash are still good."""
    bm = bmesh.new()
    bm.from_mesh(o.data)
    bm.transform(world(o))
    names = [x.name for x in o.data.materials]
    seen = set()
    for f0 in bm.faces:
        if f0 in seen:
            continue
        st, sh = [f0], []
        seen.add(f0)
        while st:
            f = st.pop()
            sh.append(f)
            for e in f.edges:
                for g in e.link_faces:
                    if g not in seen:
                        seen.add(g)
                        st.append(g)
        vs = list({v for f in sh for v in f.verts})
        lo = [min(v.co[k] for v in vs) for k in range(3)]
        hi = [max(v.co[k] for v in vs) for k in range(3)]
        mat, wide = names[sh[0].material_index], hi[0] - lo[0]
        pad = mat == BLK and wide > 1.0 and hi[2] > 1.35
        slot = mat == HNG and lo[2] > 1.37 and wide < .15
        bar = mat == HNG and lo[2] > 1.19 and hi[2] < 1.31 and hi[1] < -1.74 and .15 < wide < .25
        lamp = mat in ('MAT_Body_RedLens', 'MAT_Body_GreenLamp', CHR) and wide < .03 and .29 < lo[2] - 1.0 < .32
        if pad or slot or bar or lamp:
            ix = {v: m.vert(v.co) for v in vs}
            for f in sh:
                i = [ix[v] for v in f.verts]
                m.fan(i, mat) if len(i) > 4 else m.face(i, mat)
    bm.free()


class Cowl:
    """Inner surface of the body in front of the dash."""

    def __init__(self):
        self.t = bvh(bpy.data.objects['Part_Body_MainShell'])[0]

    def y(self, x, z):
        h = self.t.ray_cast(Vector((x, -1.70, z)), Vector((0, -1, 0)))[0]
        return h.y if h else -2.1

    def z_max(self, x, y, clear=.005):
        """Highest z at which the point (x, y) is still `clear` behind the skin."""
        z = 1.25
        while z < 1.40 and self.y(x, z + .002) < y - clear:
            z += .002
        return z


# panel section by |x|: underside, front radius; face top; top at y -1.763, -1.776, the break (y, z) and the back edge
BOTTOM = [(0, 1.187, .006), (.22, 1.187, .006), (.26, 1.1505, .006), (.32, 1.147, .006), (.40, 1.123, .018),
          (.845, 1.123, .018)]
TOP = [(0, 1.339, 1.352, 1.357, -1.834, 1.357, 1.350), (.45, 1.339, 1.352, 1.357, -1.819, 1.347, 1.311),
       (.60, 1.339, 1.352, 1.352, -1.811, 1.320, 1.297), (.672, 1.337, 1.338, 1.330, -1.812, 1.294, 1.278),
       (.73, 1.317, 1.318, 1.310, -1.812, 1.285, 1.271), (.786, 1.301, 1.300, 1.294, -1.806, 1.276, 1.258),
       (.823, 1.288, 1.286, 1.280, -1.802, 1.263, 1.200), (.845, 1.275, 1.272, 1.264, -1.800, 1.215, 1.140)]
NOTCH = (.575, .625)  # underside raised over the steering column bracket, so its bolt can be reached


def section(x, cowl):
    """Closed (y, z) loop of the panel at `x`: a sheet-metal C, open towards the firewall."""
    zb, r = lerp_table(BOTTOM, abs(x))
    zf, z1, z2, ym, z3, z4 = lerp_table(TOP, abs(x))
    if NOTCH[0] - 1e-6 <= x <= NOTCH[1] + 1e-6:
        zb = 1.170
    if -.75 < x < -.25:  # over the glovebox the top follows the cowl so the tub stays under it
        z1, z2, z3, z4 = (min(max(z, 1.300), cowl.z_max(x, y)) for y, z in
                          ((-1.763, z1), (-1.776, z2), (ym, z3), (Y_BACK, z4)))
    return [(Y_BACK, zb), (-1.776, zb), (-1.761, zb + r * .3), (Y_FACE, zb + r), (Y_FACE, zf), (-1.763, z1), (-1.776, z2),
            (ym, z3), (Y_BACK, z4), (Y_BACK, z4 - .004), (ym, z3 - .004), (Y_IN, min(zf, z2) - .005), (Y_IN, zb + r),
            (-1.776, zb + .004), (Y_BACK, zb + .004)]


def panel(m, cowl):
    xs = [0, .10, .22, .26, .32, .40, .45, .60, .672, .73, .786, .823, .845]
    xs = sorted({s * x for x in xs for s in (1, -1)} | {.555, NOTCH[0], NOTCH[1], .645, -.74, -.68, -.50, -.38})
    sec = [section(x, cowl) for x in xs]
    s = Solid()
    # outside surfaces: every edge of the section except the two vertical faces, which carry the openings
    for i in range(len(sec) - 1):
        for k in range(15):
            if k in (3, 11):
                continue
            j = (k + 1) % 15
            s.f([(xs[i], *sec[i][k]), (xs[i], *sec[i][j]), (xs[i + 1], *sec[i + 1][j]), (xs[i + 1], *sec[i + 1][k])])
    for i in (0, len(xs) - 1):
        s.cap([(xs[i], *p) for p in sec[i]])

    # glovebox tub: hole in the front face, walls back to a wall that follows the cowl, and its outer skin
    n, k = 6, 5
    us = [GX0 + (GX1 - GX0) * i / n for i in range(n + 1)]
    ws = [GZ0 + (GZ1 - GZ0) * j / k for j in range(k + 1)]
    ou = [GX0 - WALL] + us[1:-1] + [GX1 + WALL]
    ow = [GZ0 - WALL] + ws[1:-1] + [GZ1 + WALL]
    back = {(i, j): max(Y_DEEP, cowl.y(us[i], ws[j] + .008) + .008) for i in range(n + 1) for j in range(k + 1)}
    edge = [(i, 0) for i in range(n)] + [(n, j) for j in range(k)] + [(i, k) for i in range(n, 0, -1)] + \
           [(0, j) for j in range(k, 0, -1)]
    for gx, gz, y0, dy in ((us, ws, Y_FACE, 0.0), (ou, ow, Y_IN, -WALL)):
        for a, b in zip(edge, edge[1:] + edge[:1]):
            s.f([(gx[a[0]], y0, gz[a[1]]), (gx[b[0]], y0, gz[b[1]]),
                 (gx[b[0]], back[b] + dy, gz[b[1]]), (gx[a[0]], back[a] + dy, gz[a[1]])])
        for i in range(n):
            for j in range(k):
                q = [(gx[a], back[a, b] + dy, gz[b]) for a, b in ((i, j), (i + 1, j), (i + 1, j + 1), (i, j + 1))]
                s.f((q[0], q[1], q[2]))
                s.f((q[0], q[2], q[3]))
    for y, lo, hi, gx, gz in ((Y_FACE, 3, 4, us, ws), (Y_IN, 12, 11, ou, ow)):
        outer = [(x, p[lo][1]) for x, p in zip(xs, sec)] + [(x, p[hi][1]) for x, p in zip(xs, sec)][::-1]
        s.fill(outer, [[(gx[i], gz[j]) for i, j in edge]], lambda a, b, y=y: (a, y, b))
    first = len(m.f)
    s.into(m, DASH)
    for i in range(first, len(m.f)):  # the inside of the tub is unpainted dark card
        p = [m.v[k] for k in m.f[i]]
        if all(GX0 - 1e-4 < v.x < GX1 + 1e-4 and GZ0 - 1e-4 < v.z < GZ1 + 1e-4 and v.y < Y_FACE + 1e-4 for v in p) \
                and any(v.y < Y_FACE - 1e-4 for v in p):
            m.m[i] = CAVITY
    return min(back.values()), max(back.values())


def plate(m, skin):
    """Black instrument plate behind the five dials, with four screws."""
    o = [(.362, 1.228), (.374, 1.218), (.818, 1.218), (.828, 1.229), (.828, 1.262), (.815, 1.300), (.800, 1.314), (.755, 1.320),
         (.742, 1.327), (.668, 1.329), (.650, 1.346), (.600, 1.349), (.550, 1.346), (.532, 1.329), (.450, 1.326),
         (.438, 1.318), (.374, 1.318), (.362, 1.306)]
    s = Solid()
    s.loft([[pull_clear((x, y, z), GAUGES['amp'][:2], skin) if x > .79 else (x, y, z) for x, z in o] for y in (-1.7600, -1.7555)])
    s.into(m, BLK)
    for c in ((.375, 1.231), (.545, 1.228), (.655, 1.228), (.818, 1.231)):
        disc(m, c, .0042, -1.7560, -1.7530, 8, CHR)


def gauges(m, skin):
    for name, (cx, cz, ro, ri) in GAUGES.items():
        bezel(m, (cx, cz), ro, ri, skin)
        disc(m, (cx, cz), ri + .001, -1.7554, Y_DIAL, 24, BLK, 'MAT_Gauge_' + name, ri + .001)
        disc(m, (cx, cz), ri + .0017, Y_GLASS - .0003, Y_GLASS + .0003, 16, GLASS)


def hood(m, cowl):
    """Visor over the gauges. Lower edge z 1.350 and only 21 mm proud of the face, so the eye sees the speedo top."""
    s, secs = Solid(), []
    for x in (.352, .366, .45, .56, .62, .665, .69, .715):
        dz = max(0.0, x - .56) * .05  # the top droops a little towards the pillar, where the cowl closes in
        yb = max(-1.776, cowl.y(x, 1.3665 - dz) + .006)
        if yb > -1.755:
            break
        zf = lerp_table(TOP, x)[0]
        zl = min(zf - .004, 1.346)
        k = .002 if x in (.352, .715) else 0.0
        secs.append([(x, y, z) for y, z in ((-1.7365, 1.350 + k), (-1.737, 1.356 - k), (-1.752, 1.3645 - dz - k),
                                             (yb, 1.362 - dz - k), (yb, zl), (yb + .009, zl), (yb + .009, 1.350 + k))])
    s.loft(secs)
    s.into(m, BLK)
    return secs[-1][0][0]


def radiator_cover(m):
    """Close the slot between the dash face and the radiator shroud: a sloped wedge from the face bottom onto the
    shroud top (1.2 mm above it, ends closed), and behind the face a skirt down to the shroud flange, which stops the
    low sideways sightlines under the wedge. All of it forward of the radiator."""
    s = Solid()
    s.loft([[(x, y, z) for y, z in COVER] for x in COVER_X])
    s.into(m, DASH)
    s, (y0, y1) = Solid(), SKIRT_Y
    s.loft([[(x, y, z) for y, z in ((y0, SKIRT_Z), (y1, SKIRT_Z), (y1, top), (y0, top))]
            for x, top in ((x, lerp_table(BOTTOM, abs(x))[0] + .006)
                           for x in sorted(side * x for x in SKIRT_X for side in (1, -1)))])
    s.into(m, DASH)


def lips_and_heater(m):
    for x0, x1 in ((.43, .845), (-.845, -.43)):
        m.box((x0, -1.858, 1.101), (x1, -1.803, 1.124), HNG, bevel=.006)
    # heater box under the passenger end of the dash, outboard of the fuse box: casing, outlet with a flap, hose
    m.box((-.738, -1.890, .995), (-.566, -1.805, 1.112), BLK, bevel=.022)
    face = Matrix.Translation((-.650, -1.806, 1.050)) @ Matrix.Rotation(-math.pi / 2, 4, 'X')  # local +Z = +Y
    m.revolve([(0, 0), (.036, 0), (.036, .016), (.029, .016), (.027, .004), (0, .004)], HNG, face, seg=12)
    m.box((-.677, -1.801, 1.047), (-.623, -1.798, 1.053), HNG)
    ctrl = [Vector(p) for p in ((-.730, -1.848, 1.045), (-.770, -1.848, 1.040), (-.786, -1.848, 1.085), (-.786, -1.848, 1.135))]
    pts = []
    for i in range(15):
        t = i / 14
        a, b, c, d = ctrl
        pts.append(a * (1 - t) ** 3 + b * 3 * t * (1 - t) ** 2 + c * 3 * t * t * (1 - t) + d * t ** 3)
    s, rings = Solid(), []
    for i, p in enumerate(pts):
        t = (pts[min(i + 1, 14)] - pts[max(i - 1, 0)]).normalized()
        u = Vector((0, 1, 0))
        v = t.cross(u).normalized()
        r = .027 if i % 2 == 0 else .022
        rings.append([p + u * (r * math.cos(2 * math.pi * j / 8)) + v * (r * math.sin(2 * math.pi * j / 8)) for j in range(8)])
    s.loft(rings)
    s.into(m, BLK)


def collider(o, pts):
    """Convex proxy cut from a box by support planes: few faces, identity local transform."""
    c = bpy.data.objects['Col_Body_Dashboard']
    c.parent, c.matrix_parent_inverse, c.matrix_basis = o, Matrix(), Matrix()
    inv = world(o).inverted()
    pts = [inv @ p for p in pts]
    ax = [Vector(a) * s for a in ((1, 0, 0), (0, 1, 0), (0, 0, 1)) for s in (1, -1)]
    ax += [Vector(a).normalized() for a in ((1, -1.6, 0), (-1, -1.6, 0), (0, -1, 1), (0, -1, -1), (0, 1, 1.6),
                                             (1.4, -1.4, 1), (-1.4, -1.4, 1))]
    planes = [(n, max(p.dot(n) for p in pts) + .001) for n in ax]
    bm = bmesh.new()
    for (a, da), (b, db), (c2, dc) in itertools.combinations(planes, 3):
        det = a.dot(b.cross(c2))
        if abs(det) > 1e-6:
            q = (b.cross(c2) * da + c2.cross(a) * db + a.cross(b) * dc) / det
            if all(q.dot(n) <= d + 1e-5 for n, d in planes):
                bm.verts.new(q)
    bmesh.ops.remove_doubles(bm, verts=bm.verts, dist=1e-4)
    r = bmesh.ops.convex_hull(bm, input=bm.verts)
    bmesh.ops.delete(bm, geom=list({g for g in r['geom_interior'] if isinstance(g, bmesh.types.BMVert)}), context='VERTS')
    bmesh.ops.delete(bm, geom=[v for v in bm.verts if not v.link_faces], context='VERTS')
    bmesh.ops.dissolve_limit(bm, angle_limit=.01, verts=bm.verts, edges=bm.edges)
    bmesh.ops.triangulate(bm, faces=bm.faces)
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    me = bpy.data.meshes.new('Col_Body_Dashboard')
    bm.to_mesh(me)
    bm.free()
    old, c.data = c.data, me
    if old.users == 0:
        bpy.data.meshes.remove(old)
    me.name = c.name


def dashboard():
    o = bpy.data.objects['Part_Body_Dashboard']
    cowl = Cowl()
    m = Mesh()
    kept_shells(o, m)
    lo, hi = panel(m, cowl)
    plate(m, cowl.t)
    gauges(m, cowl.t)
    end = hood(m, cowl)
    n_dash = len(m.v)
    radiator_cover(m)  # after n_dash: a thin lip over the shroud is no part of the pick proxy
    lips_and_heater(m)
    m.write(o, sharp_deg=40, weld=2e-5)
    collider(o, [v for v in m.v[:n_dash] if v.y >= Y_BACK - .001 and v.z > 1.09] +
             [Vector((s * .845, y, 1.101)) for s in (1, -1) for y in (-1.858, -1.803)])
    print(f'  glovebox back wall y {lo:.3f} .. {hi:.3f} (depth {Y_FACE - hi:.3f} .. {Y_FACE - lo:.3f}); visor ends x {end:.3f}')


# ------------------------------------------------------------------ needles, lid, controls
def needles():
    for name, (cx, cz, ro, ri) in GAUGES.items():
        o = new_part('Part_Needle_' + NEEDLE[name], loc=(cx, Y_NEEDLE, cz))
        o.rotation_mode = 'XYZ'
        big = name == 'speed'
        L, w, hub = .84 * ri, .0022 if big else .0016, .0064 if big else .0045
        m, s = Mesh(), Solid()
        outline = [(-w, -.24 * ri), (w, -.24 * ri), (w * .3, L), (-w * .3, L)]
        s.loft([[(cx + x, Y_NEEDLE + y, cz + z) for x, z in outline] for y in (-.0012, .0006)])
        s.into(m, RED)
        disc(m, (cx, cz), hub, Y_NEEDLE - .0022, Y_NEEDLE + .0024, 8, BLK)
        m.write(o, sharp_deg=35, weld=1e-6)


def glovebox_lid():
    o = new_part('Part_Body_GloveboxLid', loc=LID_ORIGIN)
    bpy.context.view_layer.update()
    m, s = Mesh(), Solid()

    def ring(y, z0, ins):
        x0, x1, z1 = -.745 + ins, -.255 - ins, 1.307 - ins
        r = max(.004, .012 - ins)
        return [(p.x, y, p.y) for p in rounded([(x0, z0 + ins), (x1, z0 + ins), (x1, z1), (x0, z1)], r, 3)]
    # the bottom edge sits 3 mm above the hinge (more at the back), so the lid never dips behind the face when it swings
    s.loft([ring(-1.757, 1.1632, 0), ring(-1.750, 1.161, 0), ring(-1.7465, 1.161, .004), ring(-1.7465, 1.161, .028),
            ring(-1.7495, 1.161, .034)])
    s.into(m, DASH)
    knob = Matrix.Translation((-.50, -1.7500, 1.272)) @ Matrix.Rotation(-math.pi / 2, 4, 'X')
    m.revolve([(0, 0), (.009, 0), (.009, .007), (.015, .009), (.015, .016), (0, .018)], BLK, knob, seg=12)
    # hinge bosses: the whole M6 shank stays inside; they sit above the tub floor and turn with the lid
    for x in BOSS_X.values():
        m.box((x - .009, -1.772, BOSS_Z - BOSS_H), (x + .009, -1.7565, BOSS_Z), DASH)
    m.write(o, sharp_deg=40, weld=1e-6)
    bpy.context.view_layer.update()
    for side, x in BOSS_X.items():
        add_socket('Bolt_M6_Glovebox_' + side, o.name, (x, BOSS_Y, BOSS_Z), (0, 0, 1), 'M6')
    bpy.context.view_layer.update()


def controls():
    for n, x in (('Part_Switch_CabinLight', .010), ('Part_Lever_Choke', .100)):
        move(n, (x - world(bpy.data.objects[n]).translation.x, 0, 0))
    bpy.context.view_layer.update()


def ignition():
    """The dash key is the only ignition: the bolt of the deleted switch moves onto the dash face under it."""
    k = world(bpy.data.objects['Part_Switch_IgnitionKey']).translation
    add_socket('Bolt_M6_IgnSw', 'Part_Switch_IgnitionKey', (k.x + IGN_OFF[0], Y_FACE, k.z + IGN_OFF[1]), (0, 1, 0), 'M6')
    bpy.context.view_layer.update()
    remove(['Part_Elec_IgnitionSwitch'])


def run():
    dash_material()
    gauge_materials()
    dashboard()
    needles()
    glovebox_lid()
    controls()
    ignition()
    anchor('Anchor_Glovebox', 'Part_Body_Dashboard', (-.50, -1.850, 1.215))
    bpy.context.view_layer.update()
