"""0D.2: open-end jaws and 12-point rings at 10/13/17/19 mm + 0.2, hex socket bores, stamped sizes.

Only the two head shells of each wrench are replaced; shank, origin and envelope stay."""
import math

import bmesh
import bpy
from mathutils import Vector
from mathutils.bvhtree import BVHTree

import kit as K

SIZES = (10, 13, 17, 19)
CLEAR = .0002
# 7-segment strokes: a top, b upper right, c lower right, d bottom, e lower left, f upper left, g middle
SEG = {'0': 'abcdef', '1': 'bc', '3': 'abcdg', '7': 'abc', '9': 'abcfg'}


def glyph_quads(text, w=.0032, h=.0058, s=.0008, gap=.0012):
    """Rectangles (u0, v0, u1, v1) of the digits, centred on (0, 0); u = reading direction, v = up."""
    u = -(len(text) * w + (len(text) - 1) * gap) / 2
    out = []
    for c in text:
        if c == '1':  # narrow digit, one stroke down the middle of its cell
            out.append((u + w / 2 - s / 2, -h / 2, u + w / 2 + s / 2, h / 2))
            out.append((u + w / 2 - s * 1.6, h / 2 - s, u + w / 2 - s / 2, h / 2))
        else:
            r = {'a': (0, h / 2 - s, w, h / 2), 'd': (0, -h / 2, w, -h / 2 + s), 'g': (s, -s / 2, w - s, s / 2),
                 'b': (w - s, s / 2 if 'g' in SEG[c] else 0, w, h / 2 - s), 'c': (w - s, -h / 2 + s, w, s / 2 if 'g' in SEG[c] else 0),
                 'f': (0, s / 2 if 'g' in SEG[c] else 0, s, h / 2 - s), 'e': (0, -h / 2 + s, s, s / 2 if 'g' in SEG[c] else 0)}
            for k in SEG[c]:
                q = r[k]
                out.append((u + q[0], q[1], u + q[2], q[3]))
        u += w + gap
    return out


def stamp(o, text, place, ray, lift=.00012, nu=1, h=.0058, w=.0032):
    """Dark digit strokes lying `lift` above the surface.  place(u, v) -> point outside; ray = direction(point)."""
    tree = BVHTree.FromPolygons([v.co for v in o.data.vertices], [p.vertices[:] for p in o.data.polygons])
    g = K.Geo()

    def on(u, v):
        p = place(u, v)
        d = ray(p)
        hit = tree.ray_cast(p, d)[0]
        if hit is None:
            raise RuntimeError(f'{o.name}: stamp misses the surface')
        return hit - d * lift
    for u0, v0, u1, v1 in glyph_quads(text, w=w, h=h):
        n = nu if u1 - u0 > .0012 else 1
        for i in range(n):
            a, b = u0 + (u1 - u0) * i / n, u0 + (u1 - u0) * (i + 1) / n
            idx = g.pts([on(a, v0), on(b, v0), on(b, v1), on(a, v1)])
            g.face(idx, K.STAMP, flat=True)
    # wind every quad so that it faces the viewer (against the ray)
    for k, f in enumerate(g.f):
        p = [g.v[i] for i in f]
        if (p[1] - p[0]).cross(p[2] - p[0]).dot(ray(p[0])) > 0:
            g.f[k] = f[::-1]
    K.write(o, g)


def head_bounds(o):
    """(shank shell id, ring shell id, jaw shell id) by their place along Y."""
    bm = bmesh.new()
    bm.from_mesh(o.data)
    info = []
    for k, sh in enumerate(K.shells(bm)):
        lo, hi = K.bbox(v.co for f in sh for v in f.verts)
        info.append((k, lo, hi))
    bm.free()
    if len(info) != 3:
        raise RuntimeError(f'{o.name}: expected 3 shells, got {len(info)}')
    shank = max(info, key=lambda i: i[2].y - i[1].y)
    ring, jaw = sorted((i for i in info if i is not shank), key=lambda i: i[1].y)
    return shank, ring, jaw


def wrench(s):
    o = bpy.data.objects[f'Tool_Wrench_{s}mm']
    steel = o.data.materials[0].name
    shank, ring, jaw = head_bounds(o)
    af = s / 1000 + CLEAR
    h = af / 2
    # ring end: outer circle, 12-point bore
    yr = (ring[1].y + ring[2].y) / 2
    ro, t = (ring[2].y - ring[1].y) / 2, ring[2].z
    g = K.Geo()

    def star(i):  # double hex: corners at 1.1547 h every 30 deg, meeting points at 1.0353 h between them
        a = math.radians(i * 15)
        r = h / math.cos(math.radians(30 if i % 2 == 0 else 15))
        return r * math.cos(a), yr + r * math.sin(a)

    def rim(i, r):
        a = math.radians(i * 15)
        return r * math.cos(a), yr + r * math.sin(a)
    loops = [[(*star(i), -t) for i in range(24)], [(*rim(i, ro), -t) for i in range(24)],
             [(*rim(i, ro), t) for i in range(24)], [(*star(i), t) for i in range(24)]]
    ids = [g.pts(l) for l in loops]
    for a, b in zip(ids, ids[1:] + ids[:1]):
        g.band(a, b, steel)
    # open end: parallel flats along Y
    yc = (jaw[1].y + jaw[2].y) / 2
    rj, tj = (jaw[2].x - jaw[1].x) / 2, jaw[2].z
    yb = yc - .55 * s / 1000
    hexc = yb + s / 1000 / math.sqrt(3) + CLEAR
    a = math.asin(h / rj)
    ch = .0008
    out = [(h, yb + ch), (h - ch, yb), (-h + ch, yb), (-h, yb + ch)]
    n = 12
    a0, a1 = math.pi / 2 + a, 2.5 * math.pi - a
    out += [(rj * math.cos(a0 + (a1 - a0) * i / n), yc + rj * math.sin(a0 + (a1 - a0) * i / n)) for i in range(n + 1)]
    g2 = K.Geo()
    g2.loft([[(x, y, -tj) for x, y in out], [(x, y, tj) for x, y in out]], steel)
    # the shank must end inside each head, clear of the bore and of the slot floor
    lo_y, hi_y = yr + h * 1.1547 + .0004, yb - .0003
    for i in K.shell_verts(o, [shank[0]]):
        v = o.data.vertices[i]
        v.co.y = min(max(v.co.y, lo_y), hi_y)
    K.write(o, g, drop=[ring[0], jaw[0]])
    K.write(o, g2)
    # stamp on the top face of the shank, read along +Y
    stamp(o, str(s), lambda u, v: Vector((-v, u, .05)), lambda p: Vector((0, 0, -1)), lift=.00016, h=.0046, w=.0028)     # the flat of the thinnest shank
    o['jaw_centre'] = (0.0, hexc, 0.0)
    o['ring_centre'] = (0.0, yr, 0.0)


def socket(s):
    o = bpy.data.objects[f'Tool_Socket_{s}mm']
    P = [v.co.copy() for v in o.data.vertices]
    top, bot = max(p.z for p in P), min(p.z for p in P)
    R = max(math.hypot(p.x, p.y) for p in P)
    rd = max(math.hypot(p.x, p.y) for p in P if p.z < bot + 1e-5)
    steel_slot = [i for i, m in enumerate(o.data.materials) if m.name == 'MAT_Tool_Steel_Forged'][0]
    zs = max(o.data.vertices[v].co.z for p in o.data.polygons if p.material_index == steel_slot for v in p.vertices)
    chrome, steel = 'MAT_Tool_Chrome_Worn', 'MAT_Tool_Steel_Forged'
    h = (s / 1000 + CLEAR) / 2
    zf, c, n = zs + .0012, .0006, 18      # 18: the hex corners fall on vertices

    def ring(r, z):
        return [(r * math.cos(2 * math.pi * i / n), r * math.sin(2 * math.pi * i / n), z) for i in range(n)]

    def hexa(z):  # flats face 30, 90, ... deg; corners at 0, 60, ...
        out = []
        for i in range(n):
            a = 2 * math.pi * i / n
            r = h / math.cos((a % (math.pi / 3)) - math.pi / 6)
            out.append((r * math.cos(a), r * math.sin(a), z))
        return out
    g = K.Geo()
    loops = [ring(rd, bot), ring(rd, zs), ring(R, zs), ring(R, top - c), ring(R - c, top), hexa(top), hexa(zf)]
    ids = [g.pts(l) for l in loops]
    mats = [steel, chrome, chrome, chrome, chrome, steel]
    for a, b, m in zip(ids, ids[1:], mats):
        g.band(a, b, m)
    g.cap([ids[0]], steel)
    mid = g.pts([(0, 0, zf)])[0]     # fan: the hex floor has collinear points
    for i in range(n):
        g.face((ids[-1][i], ids[-1][(i + 1) % n], mid), steel)
    # square drive recess, shown as a dark square on the drive face
    d = .0048 if s < 17 else .0064
    q = g.pts([(-d, -d, bot - .00012), (-d, d, bot - .00012), (d, d, bot - .00012), (d, -d, bot - .00012)])
    g.face(q, K.STAMP, flat=True)
    bm = bmesh.new()
    bm.from_mesh(o.data)
    old = list(range(len(K.shells(bm))))
    bm.free()
    K.write(o, g, drop=old)
    zm = (zs + top) / 2 - .0002
    stamp(o, str(s), lambda u, v: Vector((math.sin(u / R) * .05, -math.cos(u / R) * .05, zm + v)),
          lambda p: Vector((-p.x, -p.y, 0)).normalized(), lift=.00014, nu=2)
    o['mouth'] = (0.0, 0.0, top)


def run():
    K.mat(K.STAMP, (.015, .014, .013), 0.2, .7)
    tools = [bpy.data.objects[f'Tool_{k}_{s}mm'] for k in ('Wrench', 'Socket') for s in SIZES]
    texels = {o.name: K.density(o) for o in tools}
    for s in SIZES:
        wrench(s)
        socket(s)
    for o in tools:
        K.box_uv(o, texels[o.name])
