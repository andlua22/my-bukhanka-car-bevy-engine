"""0C step 5, module 04 (body): triangle savings, bolts, holes, colliders, fuel filler anchors.

Module 04 starts at 58,838 of 60,000 triangles and the holes add about 5,100, so slim() first removes vertices that
carry neither shape nor shading (about 4,700 triangles)."""
import math
import os
import sys

import bmesh
import bpy
import numpy as np
from mathutils import Matrix, Vector
from mathutils.bvhtree import BVHTree

import uaz_tools as T

sys.path.append(os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), 'phase0b'))
from common import collider  # noqa: E402

O = bpy.data.objects
COLL = '04_Body_Bukhanka'
ANG, PLANE, DEV = 3.0, .5, .0004    # slim(): shading (deg), face tilt (deg), surface drift (m)


def module():
    return list(bpy.data.collections[COLL].all_objects)


# ------------------------------------------------------------------ triangle savings
def _bary(p, a, b, c):
    v0, v1, v2 = b - a, c - a, p - a
    d00, d01, d11, d20, d21 = v0.dot(v0), v0.dot(v1), v1.dot(v1), v2.dot(v0), v2.dot(v1)
    den = d00 * d11 - d01 * d01
    if abs(den) < 1e-20:
        return None
    v, w = (d11 * d20 - d01 * d21) / den, (d00 * d21 - d01 * d20) / den
    return (1 - v - w, v, w)


def _weigh(vals, w):
    return vals[0] * w[0] + vals[1] * w[1] + vals[2] * w[2]


def _on_tri(p, P):
    """(distance, barycentric) of p over the triangle P; None if it does not project into it."""
    n = (P[1] - P[0]).cross(P[2] - P[0])
    if n.length < 1e-12:
        return None
    n.normalize()
    h = n.dot(p - P[0])
    b = _bary(p - n * h, *P)
    return None if b is None or min(b) < -1e-4 else (abs(h), b)


class _Orig:
    """The surface as it was: every change is also compared against this, so small steps cannot add up."""

    def __init__(self, tris):
        self.tris = tris        # (corner positions, corner normals, face normal, material)
        self.tree = BVHTree.FromPolygons([p for t in tris for p in t[0]], [(3 * i, 3 * i + 1, 3 * i + 2) for i in range(len(tris))])

    def agrees(self, p, n_face, n_shade, mat, cos_shade):
        for sign in (1, -1):
            start, d = p + n_face * sign * (DEV + 1e-5), -n_face * sign
            left = 2 * DEV + 2e-5
            while left > 0:
                loc, _, i, dist = self.tree.ray_cast(start, d, left)
                if loc is None:
                    break
                P, N, fn, m = self.tris[i]
                if m == mat and fn.dot(n_face) > .99:
                    b = _bary(loc, *P)
                    if b and _weigh(N, b).normalized().dot(n_shade) >= cos_shade:
                        return True
                start, left = loc + d * 2e-6, left - dist - 2e-6
        return False


def _grid(P):
    """Barycentric weights spread over the triangle, about one every 12 mm."""
    k = min(max(int(max((P[i] - P[i - 1]).length for i in range(3)) / .012), 2), 12)
    w = [((i + a) / k, (j + a) / k) for a in (1 / 3, 2 / 3) for i in range(k) for j in range(k) if i + j + 2 * a <= k]
    return [(a, b, 1 - a - b) for a, b in w] + [(.96, .02, .02), (.02, .96, .02), (.02, .02, .96)]


def slim(o):
    """Collapse vertices that carry no shape: the surface stays within DEV and the shading within ANG of what it was.

    Edge collapses only, so closed shells stay closed; corner normals, materials and UVs are carried over."""
    me = o.data
    textured = {i for i, m in enumerate(me.materials) if m and m.use_nodes and any(n.type == 'TEX_IMAGE' for n in m.node_tree.nodes)}
    custom = T._keep_normals(me)
    before = T.tris(o)
    bm = bmesh.new()
    bm.from_mesh(me)
    # split quads the way Blender draws and exports them, so bent ones keep their shape
    bm.faces.layers.int.new('_quad')
    qid = bm.faces.layers.int['_quad']
    quads = {}
    for i, f in enumerate([f for f in bm.faces if len(f.verts) > 3], 1):
        f[qid] = i
        quads[i] = set(f.verts)
    bmesh.ops.triangulate(bm, faces=[f for f in bm.faces if len(f.verts) > 3], quad_method='FIXED', ngon_method='EAR_CLIP')
    bm.normal_update()
    lay = bm.loops.layers.float_vector.get('_hole_n')
    uv = bm.loops.layers.uv.active
    cos_shade, cos_plane = math.cos(math.radians(ANG)), math.cos(math.radians(PLANE))
    if not custom:          # no hand-set normals: leave the mesh alone, its shading follows the faces
        bm.free()
        return 0

    def nrm(l):
        return Vector(l[lay])

    def corner(f, v):
        return next(l for l in f.loops if l.vert == v)
    orig = _Orig([([l.vert.co.copy() for l in f.loops], [nrm(l) for l in f.loops], f.normal.copy(), f.material_index) for f in bm.faces])
    # points of the original surface, carried along by whichever face covers them now
    fid = bm.faces.layers.int.new('_slim')
    cover = []
    for i, (f, (P, N, fn, _)) in enumerate(zip(bm.faces, orig.tris)):
        f[fid] = i
        cover.append([(_weigh(P, w), _weigh(N, w).normalized(), fn) for w in _grid(P)])
    total = 0
    while True:
        start = total
        for v in list(bm.verts):
            if not v.is_valid:
                continue
            faces = list(v.link_faces)
            if not faces or len(faces) > 24 or any(f.material_index in textured for f in faces) \
                    or any(len(e.link_faces) != 2 for e in v.link_edges):
                continue
            for e0 in sorted(v.link_edges, key=lambda e: e.calc_length()):
                u = e0.other_vert(v)
                dead = [f for f in faces if u in f.verts]
                if len(dead) != 2:
                    continue
                opp = {x for f in dead for x in f.verts if x not in (u, v)}
                around = {e.other_vert(u) for e in u.link_edges} & {e.other_vert(v) for e in v.link_edges}
                if around != opp or len(opp) != 2:      # link condition: stays manifold
                    continue
                live, at_u = [f for f in faces if f not in dead], list(u.link_faces)
                new, ok = [], True
                for f in live:
                    ls = list(f.loops)
                    P = [u.co if l.vert == v else l.vert.co for l in ls]
                    cr = (P[1] - P[0]).cross(P[2] - P[0])
                    mine = corner(f, v)
                    cands = [corner(g, u) for g in at_u if g.material_index == f.material_index and g.normal.dot(f.normal) > cos_plane]
                    if cr.length < 4e-9 or cr.normalized().dot(f.normal) < cos_plane or not cands \
                            or any(set(g.verts) == {u if x == v else x for x in f.verts} for g in at_u):
                        ok = False
                        break
                    best = min(cands, key=lambda l: nrm(l).angle(nrm(mine), 0))
                    N = [nrm(best) if l.vert == v else nrm(l) for l in ls]
                    new.append((f, P, N, best[uv].uv.copy() if uv else None, cr.normalized()))
                if not ok:
                    continue
                # material borders may only slide along themselves
                area = {}
                for f in faces:
                    area[f.material_index] = area.get(f.material_index, 0) + f.calc_area()
                for f, P, *_ in new:
                    area[f.material_index] -= (P[1] - P[0]).cross(P[2] - P[0]).length / 2
                if any(abs(a) > 3e-5 for a in area.values()):
                    continue
                # every original point under the old faces must still be covered, with the same shading ...
                moved = [[] for _ in new]
                for f in faces:
                    for p, want, fn in cover[f[fid]]:
                        for i, (g, P, N, _, n) in enumerate(new):
                            if g.material_index != f.material_index or n.dot(fn) < cos_plane:
                                continue
                            hit = _on_tri(p, P)
                            if hit and hit[0] <= DEV and _weigh(N, hit[1]).normalized().dot(want) >= cos_shade:
                                moved[i].append((p, want, fn))
                                break
                        else:
                            ok = False
                            break
                    if not ok:
                        break
                if not ok:
                    continue
                # ... and the new faces must lie on the original surface
                if not all(orig.agrees(_weigh(P, w), n, _weigh(N, w).normalized(), f.material_index, cos_shade)
                           for f, P, N, _, n in new for w in _grid(P)):
                    continue
                for (f, *_), points in zip(new, moved):
                    cover[f[fid]] = points
                sharp = [e.other_vert(v) for e in v.link_edges if not e.smooth]
                for f, P, N, tc, _ in new:
                    l = corner(f, v)
                    l[lay] = N[list(f.loops).index(l)]
                    if tc is not None:
                        l[uv].uv = tc
                bmesh.ops.weld_verts(bm, targetmap={v: u})
                for x in sharp:
                    if x != u and x.is_valid:
                        e = bm.edges.get((u, x))
                        if e:
                            e.smooth = False
                total += 1
                break
        bm.normal_update()
        if total == start:
            break
    # faces no collapse reached go back to the quads they were, so the .blend stays editable
    halves = {}
    for f in bm.faces:
        if f[qid]:
            halves.setdefault(f[qid], []).append(f)
    for i, fs in halves.items():
        if all(v.is_valid for v in quads[i]) and len(fs) == len(quads[i]) - 2 and {v for f in fs for v in f.verts} == quads[i]:
            bmesh.utils.face_join(fs)
    bm.faces.layers.int.remove(bm.faces.layers.int['_slim'])
    bm.faces.layers.int.remove(bm.faces.layers.int['_quad'])
    if total:
        bm.to_mesh(me)
    bm.free()
    me.update()
    T._restore_normals(me)
    return before - T.tris(o) if total else 0


def savings():
    n = 0
    for o in module():
        if o.type == 'MESH' and o.name.startswith(('Part_', 'Leg_')):
            d = slim(o)
            n += d
            if d > 20:
                print('  slim', o.name, -d)
    print('  slim total', -n)


# ------------------------------------------------------------------ bolts and holes
SEAT_SHANK = .010       # M8 bolts have 12 mm; their tips showed under the thin plate of the front tubs
LAMP_SCREW_X = .078     # the dome lamps' screw: in an ear just outside the housing (r .072)
EAR_DROP = .0050        # the ear is .8 d thick and lies against the roof lining


def sockets():
    return sorted((o for o in module() if o.name.startswith('Socket_Bolt_')), key=lambda o: o.name)


def shorten_seat_bolts():
    for s in sockets():
        if s.name.startswith('Socket_Bolt_M8_Seat_'):
            for v in s.children[0].data.vertices:
                if v.co.z < -.001:
                    v.co.z = -SEAT_SHANK


def move_lamp_screws():
    """Front screw: was inside the lamp pointing into the roof. Rear screw: was on the bare roof beside the lamp, where
    its ear would have been buried in the lining. Both now hang under an ear of their lamp, head down."""
    shell = T.bvh(O['Part_Body_MainShell'])[0]
    for sock, lamp in (('Socket_Bolt_M6_CabinLamp', 'Part_Elec_CabinLamp'),
                       ('Socket_Bolt_M6_CabinLampRear', 'Part_Elec_CabinLamp_Rear')):
        at = T.world(O[lamp]).translation
        x, y = at.x + LAMP_SCREW_X, at.y
        d = .006
        roof = min(shell.ray_cast(Vector((x + dx, y + dy, at.z - .05)), Vector((0, 0, 1)), .15)[0].z
                   for dx in (-1.4 * d, 0, 1.4 * d) for dy in (-1.4 * d, 0, 1.4 * d))
        s = O[sock]
        world = Matrix.Translation((x, y, roof - EAR_DROP)) @ Matrix.Rotation(math.pi, 4, 'X')
        s.matrix_basis = (T.world(s.parent) @ s.matrix_parent_inverse).inverted() @ world
    bpy.context.view_layer.update()


def holes():
    for s in sockets():
        part = None
        if s.name == 'Socket_Bolt_M6_IgnSw':
            part = 'Part_Body_Dashboard'        # the screw holds the lock to the dash, below the key
        elif s.name.startswith('Socket_Bolt_M6_FoldTable_'):
            # the pivot screw's head rests on the hanger (part of the shell); the table's ear gets its own hole first
            T.cut_hole(s, part='Part_Body_FoldingTable')
            part = 'Part_Body_MainShell'
        if part:
            s['hole_part'] = part
        T.seat_bolt(s)
        r = T.cut_hole(s)
        ok, info = T.hole_test(s)
        if not ok or r == 'boss':
            print('  hole', s.name, r, '' if ok else info)


# ------------------------------------------------------------------ colliders
def _directions():
    d = [Vector((x, y, z)) for x in (-1, 0, 1) for y in (-1, 0, 1) for z in (-1, 0, 1) if x or y or z]
    bm = bmesh.new()
    bmesh.ops.create_icosphere(bm, subdivisions=2, radius=1)
    d += [v.co.copy() for v in bm.verts]
    bm.free()
    return [v.normalized() for v in d]


def hull_points(o):
    """The part's outermost vertices in 68 directions of its own frame (world coordinates); flat things get 3 mm."""
    M = T.world(o)
    local = [v.co for v in o.data.vertices]
    pick = {max(range(len(local)), key=lambda i: local[i].dot(d)) for d in _directions()}
    pts = [M @ local[i] for i in sorted(pick)]
    P = np.array([M @ v for v in local])
    n = np.linalg.eigh(np.cov((P - P.mean(0)).T))[1][:, 0]
    h = P @ n
    if np.ptp(h) < .003:
        n = Vector(n)
        pts = [p + n * s for p in pts for s in (-.0015, .0015)]
    return pts


# existing proxies built anew: the wheel's was not convex, the rear lamp grew the ear of its screw
REBUILD = ('Part_Body_SteeringWheel', 'Part_Elec_CabinLamp_Rear')


def colliders():
    for o in module():
        has = any(c.name.startswith('Col_') for c in o.children)
        if o.type != 'MESH' or not o.name.startswith('Part_') or has and o.name not in REBUILD:
            continue
        collider('Col_' + o.name[len('Part_'):], o.name, hull_points(o))
    # loose vertices inside the existing proxies
    for o in module():
        for c in o.children:
            if c.name.startswith('Col_'):
                bm = bmesh.new()
                bm.from_mesh(c.data)
                loose = [v for v in bm.verts if not v.link_faces]
                if loose:
                    bmesh.ops.delete(bm, geom=loose, context='VERTS')
                    bm.to_mesh(c.data)
                    print('  proxy', c.name, 'loose vertices removed', len(loose))
                bm.free()


def anchors():
    """Anchor_FuelFiller_L (-X) / _R (+X): the filler neck behind each flap (on the flap's inner face)."""
    flaps = [o for o in module() if o.name.startswith('Part_Body_FuelFlap_')]
    for o in flaps:
        M = T.world(o)
        P = [M @ v.co for v in o.data.vertices]
        lo, hi = (Vector([f(p[i] for p in P) for i in range(3)]) for f in (min, max))
        c = (lo + hi) / 2
        side = 'L' if c.x < 0 else 'R'
        c.x = hi.x if c.x < 0 else lo.x
        T.anchor('Anchor_FuelFiller_' + side, 'Part_Body_MainShell', c)


def run():
    bpy.context.view_layer.update()
    savings()
    shorten_seat_bolts()
    move_lamp_screws()
    holes()
    colliders()
    anchors()
    bpy.context.view_layer.update()
    print('  module 04 triangles', T.tri_report()['04'])
