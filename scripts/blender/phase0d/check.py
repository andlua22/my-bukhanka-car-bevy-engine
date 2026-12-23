"""Phase 0D acceptance.  Prints PASS / FAIL lines.  Works on a finished file (OUT `-`)."""
import math
from collections import Counter

import bmesh
import bpy
from mathutils import Matrix, Vector as V
from mathutils.bvhtree import BVHTree

import kit as K
import uaz_tools as T

# world origins in the 0C file: none of these may move
ORIGINS = {
    'Item_Backpack_Canvas': (3.3, -.4, 0), 'Item_Canister_Coolant_5L': (4.76, .16, 0), 'Item_Canister_MotorOil_5L': (4.76, -.26, 0),
    'Item_Funnel': (4.76, .56, 0), 'Item_Jerrycan_20L': (4.76, -.72, 0), 'Item_Rag': (4.38, .58, 0),
    'Part_Backpack_Flap': (3.3, -.315, .405), 'Part_Jack_Piston': (3.3, .06, .12), 'Part_Toolbox_Lid': (3.25, -.785, .175),
    'Tool_BottleJack': (3.3, .05, 0), 'Tool_Hammer': (4.14, -.38, .02), 'Tool_LugWrench_Cross': (4.36, -.12, .018),
    'Tool_OilDrainPan': (3.3, .72, 0), 'Tool_OilFilterWrench': (3.85, .59, .016), 'Tool_Pliers': (3.85, .48, .01),
    'Tool_Ratchet_Handle': (3.85, .22, .022), 'Tool_Screwdriver_Flat': (3.85, .39, .016), 'Tool_Socket_10mm': (3.76, .3, .014),
    'Tool_Socket_13mm': (3.802, .3, .015), 'Tool_Socket_17mm': (3.844, .3, .017), 'Tool_Socket_19mm': (3.886, .3, .018),
    'Tool_SparkPlugWrench': (4.16, .32, .23), 'Tool_Toolbox_Metal': (3.25, -.9, 0), 'Tool_WorkLamp': (3.3, .34, .064),
    'Tool_Wrench_10mm': (3.85, -.18, .0032), 'Tool_Wrench_13mm': (3.85, -.1, .0032), 'Tool_Wrench_17mm': (3.85, -.01, .0042),
    'Tool_Wrench_19mm': (3.85, .09, .0047), 'Part_Jack_Arm_Trolley': (1.15, .18, .142), 'Part_Jack_Piston_5T': (.2262, 0, .225),
    'Tool_BottleJack_5T': (.2262, 0, 0), 'Tool_FloorJack_Trolley': (1.15, 0, 0), 'Lamp_Ceiling_EnamelPendant': (-1.55, 0, 1.55),
    'Lamp_Pit_BulkheadCage': (1.15, 0, .95), 'Lamp_Tripod_HalogenTwin': (2.15, 0, 0),
}
NEW_ITEMS = ['Item_FootPump'] + ['Item_Spare_' + n for n in ('AirFilter', 'OilFilter', 'FuelFilter', 'SparkPlug', 'Rotor', 'VBelt',
                                                            'Piston', 'ConRod', 'Tire_Summer', 'Tire_Winter', 'Tire_Studded', 'Chains')]
HEADS = [f'Tool_{k}_{s}mm' for k in ('Wrench', 'Socket') for s in (10, 13, 17, 19)] + [
    'Tool_Ratchet_Handle', 'Tool_Screwdriver_Flat', 'Tool_SparkPlugWrench', 'Tool_LugWrench_Cross', 'Tool_OilFilterWrench']
JACKS = (('Tool_BottleJack', 'Part_Jack_Piston', 'Part_Jack_Sleeve', 'Anchor_Jack_Pad', .28),
         ('Tool_BottleJack_5T', 'Part_Jack_Piston_5T', 'Part_Jack_Sleeve_5T', 'Anchor_Jack_Pad_5T', .38))
LID = {'Part_Toolbox_Lid': -1.65, 'Part_Backpack_Flap': -1.85}
results = Counter()


def say(ok, msg):
    results['PASS' if ok else 'FAIL'] += 1
    print('PASS' if ok else 'FAIL', msg)


def get(n):
    return bpy.data.objects.get(n)


def tree(objs, matrix=None):
    """One BVH over several objects in world space (matrix: extra transform per object)."""
    P, F = [], []
    for o in objs:
        M = (matrix or {}).get(o, Matrix()) @ T.world(o)
        n = len(P)
        P += [M @ v.co for v in o.data.vertices]
        F += [[n + i for i in p.vertices] for p in o.data.polygons]
    return BVHTree.FromPolygons(P, F)


def lbounds(o):
    return K.bbox(v.co for v in o.data.vertices)


def anchors():
    items = [o for c in (K.C06, K.C08) for o in bpy.data.collections[c].all_objects
             if o.type == 'MESH' and o.name.startswith(('Tool_', 'Item_'))]
    bad = [o.name for o in items if not (a := get('Anchor_Grip_' + o.name)) or a.parent != o]
    say(not bad and len(items) == 40, f'0D.1 Anchor_Grip_ child on every Tool_/Item_ ({len(items)} nodes); missing {bad}')
    far = []
    for o in items:
        a = get('Anchor_Grip_' + o.name)
        kids = [o, *(c for c in o.children if c.type == 'MESH' and c.name.startswith('Part_'))]
        pts = [T.world(k) @ v.co for k in kids for v in k.data.vertices]
        lo, hi = K.bbox(pts)
        p = T.world(a).translation
        d = math.dist(p, [min(max(p[i], lo[i]), hi[i]) for i in range(3)])
        if d > .03:
            far.append((o.name, round(d, 3)))
    say(not far, f'0D.1 grips are inside or within 30 mm of the bounds of their item {far}')
    bad = [n for n in HEADS if not (a := get('Anchor_Head_' + n)) or a.parent != get(n)]
    say(not bad, f'0D.1 Anchor_Head_ on {len(HEADS)} working ends; missing {bad}')
    bad = []
    for n in HEADS:
        a, o = get('Anchor_Head_' + n), get(n)
        p = T.world(a).translation
        hit = tree([o]).find_nearest(p)
        if hit[3] > .06 if n == 'Tool_OilFilterWrench' else hit[3] > .016:
            bad.append((n, round(hit[3], 4)))
    say(not bad, f'0D.1 heads sit at their working end (within 16 mm of metal, band centre 60 mm) {bad}')


def flats(o, centre, dirs):
    """Perpendicular distance from `centre` (local) to every face a radial ray hits, for faces parallel to Z."""
    t = BVHTree.FromPolygons([v.co for v in o.data.vertices], [p.vertices[:] for p in o.data.polygons])
    out = []
    for deg in dirs:
        a = math.radians(deg)
        d = V((math.cos(a), math.sin(a), 0))
        hit, n, _, _ = t.ray_cast(V(centre), d)
        if hit is None:
            out.append(None)
        else:
            out.append(abs((hit - V(centre)).dot(n)))
    return out, t


def jaws():
    for s in (10, 13, 17, 19):
        af = s + .2
        o = get(f'Tool_Wrench_{s}mm')
        c = V(o['jaw_centre'])
        flat = af / 1000 / math.sqrt(3) / 2 * .8      # sample along the flats of a hex sitting in the jaw
        widths = []
        for dy in (-flat, 0, flat):
            d, _ = flats(o, c + V((0, dy, 0)), (0, 180))
            widths.append(None if None in d else round((d[0] + d[1]) * 1000, 3))
        ok = all(w and abs(w - af) < .02 for w in widths)
        say(ok, f'0D.2 wrench {s}: open jaw across flats {widths} mm (want {af})')
        _, t = flats(o, c, ())
        foul = [deg for deg in range(0, 360, 5)     # a bolt head of exactly s mm across flats drops in
                for d in [V((math.cos(math.radians(deg)), math.sin(math.radians(deg)), 0))]
                for hit in [t.ray_cast(c, d)[0]]
                if hit and (hit - c).length < s / 2000 / math.cos(math.radians((deg + 30) % 60 - 30)) - 1e-6]     # flats face +-X
        say(not foul, f'0D.2 wrench {s}: a {s} mm hex fits at Anchor_Head (fouled at {foul[:8]} deg)')
        d, _ = flats(o, o['ring_centre'], [k + .5 for k in range(360)])
        ring = [x for x in d if x is not None]
        lo, hi = (round(min(ring) * 2000, 3), round(max(ring) * 2000, 3)) if ring else (0, 0)
        say(len(ring) == 360 and abs(lo - af) < .02 and abs(hi - af) < .02,
            f'0D.2 wrench {s}: 12-point ring across flats {lo}..{hi} mm (want {af}), 360 rays')
        o = get(f'Tool_Socket_{s}mm')
        top = o['mouth'][2]
        d, _ = flats(o, (0, 0, top - .005), [k + .5 for k in range(360)])
        hx = [x for x in d if x is not None]
        lo, hi = (round(min(hx) * 2000, 3), round(max(hx) * 2000, 3)) if hx else (0, 0)
        say(len(hx) == 360 and abs(lo - af) < .02 and abs(hi - af) < .02,
            f'0D.2 socket {s}: hex bore across flats {lo}..{hi} mm (want {af}), 360 rays')
        t = BVHTree.FromPolygons([v.co for v in o.data.vertices], [p.vertices[:] for p in o.data.polygons])
        hit = t.ray_cast(V((.0004, .0003, top + .02)), V((0, 0, -1)))[0]
        depth = (top - hit.z) * 1000 if hit else 0
        say(depth > 10, f'0D.2 socket {s}: bore depth {depth:.1f} mm')
        for n in (f'Tool_Wrench_{s}mm', f'Tool_Socket_{s}mm'):
            m = [i for i, mm in enumerate(get(n).data.materials) if mm.name == K.STAMP]
            k = sum(p.material_index in m for p in get(n).data.polygons)
            say(k >= 5, f'0D.2 {n}: stamped size present ({k} stamp faces)')


def open_rotation(name):
    o = get(name)
    p = T.world(o).translation
    return Matrix.Translation(p) @ Matrix.Rotation(LID[name], 4, 'X') @ Matrix.Translation(-p)


def lids():
    knuckle = V((3.25, -.9 + .115, .175))
    d = (T.world(get('Part_Toolbox_Lid')).translation - knuckle).length
    say(d < .002, f'0D.3 toolbox lid origin on the hinge knuckle axis ({d * 1000:.1f} mm)')
    o = get('Part_Backpack_Flap')
    lo, hi = lbounds(o)
    say(abs(hi.y) < .01 and abs(lo.z) < .2 and hi.z > 0, f'0D.3 backpack flap origin on its back edge (mesh ends {hi.y * 1000:.1f} mm behind it)')
    for n in LID:
        c = get('Col_' + ('Toolbox_Lid' if 'Toolbox' in n else 'Backpack_Flap'))
        say(c is not None and c.parent == get(n), f'0D.3 {n} has its Col_')
    for body, lid, prefix, count in (('Tool_Toolbox_Metal', 'Part_Toolbox_Lid', 'Toolbox', 8),
                                     ('Item_Backpack_Canvas', 'Part_Backpack_Flap', 'Backpack', 10)):
        slots = [get(f'Anchor_Slot_{prefix}_{i:02}') for i in range(1, count + 1)]
        say(all(s and s.parent == get(body) for s in slots) and not get(f'Anchor_Slot_{prefix}_{count + 1:02}'),
            f'0D.3 Anchor_Slot_{prefix}_01..{count:02} under {body}')
        L, B = get(lid), get(body)
        t_lid = tree([L], {L: open_rotation(lid)})
        t_body = tree([B])
        inside = tree([B])
        blocked, open_sky, walled, floors = [], [], [], []
        bl, bh = K.bbox(T.world(B) @ v.co for v in B.data.vertices)
        for s in slots:
            p = T.world(s).translation
            up = V((0, 0, 1))
            if t_lid.ray_cast(p, up)[0] or t_body.ray_cast(p, up)[0]:
                blocked.append(s.name[-2:])
            down = inside.ray_cast(p, -up)[0]
            floors.append(round((p.z - down.z) * 1000) if down else None)
            for d in (V((1, 0, 0)), V((-1, 0, 0)), V((0, 1, 0)), V((0, -1, 0))):
                h = inside.ray_cast(p, d)[0]
                if not h or not all(bl[i] - 1e-4 <= h[i] <= bh[i] + 1e-4 for i in range(3)):
                    walled.append(s.name[-2:])
        say(not blocked, f'0D.3 {body}: straight up from every slot is clear with the lid open {LID[lid]} rad; blocked {blocked}')
        say(not walled and all(f is not None for f in floors),
            f'0D.3 {body}: every slot is inside the cavity (walls on 4 sides, floor below); floor distances mm {floors}')
        swept = [v for v in (open_rotation(lid) @ T.world(L) @ q.co for q in L.data.vertices)
                 if bl.x + .012 < v.x < bh.x - .012 and T.world(B).translation.y - .075 < v.y < T.world(B).translation.y + .075
                 and v.z < .165]
        say(not swept, f'0D.3 {lid} open: no vertex inside the cavity below the rim ({len(swept)})')
    B = get('Tool_Toolbox_Metal')
    t = tree([B])
    hollow = []
    for x in (-.17, -.02, .08):
        h = t.ray_cast(T.world(B) @ V((x, .025, .165)), V((0, 0, -1)))[0]
        hollow.append(round(h.z, 3) if h else None)
    say(all(z is not None and z < .012 for z in hollow), f'0D.3 toolbox hollow: rays from the rim reach the floor at z {hollow}')
    B = get('Item_Backpack_Canvas')
    h = tree([B]).ray_cast(T.world(B) @ V((0, 0, .5)), V((0, 0, -1)))[0]
    say(h is not None and h.z < .02, f'0D.3 backpack hollow: a ray down the mouth reaches the floor at z {round(h.z, 3) if h else None}')


# lane / slot -> tools that have to fit there when their origin and rotation are the anchor's
FITS = {'Toolbox': (((1, 2, 3, 4), ('Wrench_10mm', 'Wrench_13mm', 'Wrench_17mm', 'Wrench_19mm', 'Ratchet_Handle', 'Screwdriver_Flat')),
                    ((2, 3), ('Hammer', 'Pliers', 'OilFilterWrench')),
                    ((5, 6, 7, 8), ('Socket_10mm', 'Socket_13mm', 'Socket_17mm', 'Socket_19mm'))),
        'Backpack': ((tuple(range(1, 11)), ('Wrench_10mm', 'Wrench_19mm', 'Ratchet_Handle', 'Screwdriver_Flat', 'Pliers',
                                            'Socket_19mm')),
                     ((2, 3, 4, 7, 8, 9), ('Hammer', 'OilFilterWrench')))}
CAVITY = {'Toolbox': ((-.232, -.107, .008), (.232, .107, .175)), 'Backpack': ((-.160, -.080, .014), (.160, .080, .46))}


def fits():
    for prefix, groups in FITS.items():
        B = get('Tool_Toolbox_Metal' if prefix == 'Toolbox' else 'Item_Backpack_Canvas')
        lo, hi = CAVITY[prefix]
        bad, n = [], 0
        for slots, tools in groups:
            for i in slots:
                A = T.world(B).inverted() @ T.world(get(f'Anchor_Slot_{prefix}_{i:02}'))
                for t in tools:
                    n += 1
                    P = [A @ v.co for v in get('Tool_' + t).data.vertices]
                    a, b = K.bbox(P)
                    out = max(max(lo[k] - a[k], b[k] - hi[k]) for k in range(3))
                    if out > .001:
                        bad.append((i, t, round(out * 1000, 1)))
        say(not bad, f'0D.3 {prefix}: {n} tool/slot placements stay inside the cavity (slot, tool, mm outside) {bad[:8]}')


def containers():
    for n in ('Item_Jerrycan_20L', 'Item_Canister_MotorOil_5L', 'Item_Canister_Coolant_5L', 'Tool_OilDrainPan'):
        a, o = get('Anchor_Spout_' + n), get(n)
        say(a is not None and a.parent == o, f'0D.5 Anchor_Spout_{n}')
        if not a:
            continue
        M = T.world(a)
        p, axis = M.translation, (M.to_3x3() @ V((0, 0, 1))).normalized()
        t = tree([o])
        if n == 'Tool_OilDrainPan':
            # pour channel: from above the channel floor at three points across the lip, pan wall included
            zs = [t.ray_cast(V((x, p.y, .3)), V((0, 0, -1)))[0].z for x in (p.x - .004, T.world(o).translation.x + .218,
                                                                              T.world(o).translation.x + .204)]
            say(all(z < .09 for z in zs), f'0D.5 {n}: pouring notch through wall and rim, floor heights {[round(z, 3) for z in zs]} (rim .106)')
            continue
        side = axis.orthogonal().normalized()
        deep = []
        for off in (V(), side * .008, side * -.008):
            h = t.ray_cast(p + off + axis * .05, -axis)[0]
            deep.append(round(((p - h).dot(axis)) * 1000) if h else None)
        say(all(d is not None and d > 30 for d in deep), f'0D.5 {n}: real opening, rays down the neck travel {deep} mm past the mouth')
        rim = [t.ray_cast(p - axis * .006, (side * math.cos(k) + axis.cross(side) * math.sin(k)).normalized())[3]
               for k in [i * math.pi / 4 for i in range(8)]]
        say(all(r and r < .025 for r in rim), f'0D.5 {n}: neck is a tube, bore radius {round(max(r or 0 for r in rim) * 1000, 1)} mm')
    for n, litres in (('Tool_OilDrainPan', 9.0), ('Item_Canister_MotorOil_5L', 5.0), ('Item_Canister_Coolant_5L', 5.0)):
        f = get('Part_FluidLevel_' + n)
        say(f is not None and f.parent == get(n), f'0D.5 Part_FluidLevel_{n} child of its container')
        if not f:
            continue
        P = [v.co for v in f.data.vertices]
        zs = [p.z for p in P]
        area = sum(p.area for p in f.data.polygons)
        o = T.world(f).translation
        below = tree([get(n)]).ray_cast(o + V((.0003, .0004, .001)), V((0, 0, -1)))[0]
        vol = area * max(zs) * 1000
        say(below is not None and abs(below.z - o.z) < .0015 and max(zs) - min(zs) < 1e-6 and abs(vol - litres) < .15,
            f'0D.5 {f.name}: origin {((o.z - below.z) * 1000 if below else -1):.1f} mm above the floor, full at {max(zs) * 1000:.1f} mm = {vol:.2f} L')
        t = tree([get(n)])
        c = o + V((0, 0, max(zs)))
        out = [1 for p in P if (lambda w: t.ray_cast(c, (w - c).normalized(), (w - c).length)[0])(o + p)]
        say(not out, f'0D.5 {f.name}: surface does not cut the walls at full ({len(out)} corners outside)')


def jacks():
    for body, piston, sleeve, pad, lift in JACKS:
        B, P, S = get(body), get(piston), get(sleeve)
        say(S is not None and S.parent == B and P.parent == B, f'0D.4 {piston} and {sleeve} are siblings under {body}')

        def zr(o):
            z = [(T.world(o) @ v.co).z for v in o.data.vertices]
            return min(z), max(z)
        col = max((z for z in [(T.world(B) @ v.co) for v in B.data.vertices] if math.hypot(z.x - T.world(P).translation.x,
                  z.y - T.world(P).translation.y) < .04), key=lambda p: p.z).z
        floor = zr(B)[0]
        p0, p1 = zr(P)
        s0, s1 = zr(S)
        ram_top = max((T.world(P) @ v.co).z for v in P.data.vertices if math.hypot(v.co.x, v.co.y) > .017 and (T.world(P) @ v.co).z < p1 - .04)
        o1 = col - (s0 + lift / 2)
        o2 = (s1 + lift / 2) - (p0 + lift)
        say(o1 >= .02 - 1e-5 and o2 >= .02 - 1e-5,
            f'0D.4 {body} at {lift} m: sleeve/body overlap {o1 * 1000:.1f} mm, ram/sleeve overlap {o2 * 1000:.1f} mm (>= 20)')
        say(floor <= s0 and floor <= p0 and s1 <= col + .0015,
            f'0D.4 {body} at rest: stages inside the body (floor {floor:.3f}, sleeve {s0:.3f}..{s1:.3f}, body top {col:.3f}); '
            f'ram {ram_top - p0:.3f} m, sleeve {s1 - s0:.3f} m, saddle top {p1:.4f}')
        a = get(pad)
        say(a is not None and a.parent == P and abs(T.world(a).translation.z - p1) < .001, f'0D.4 {pad} on top of the saddle')
        for o in (P, S):
            c = get('Col_' + o.name[5:])
            say(c is not None and c.parent == o, f'0D.4 {o.name} has Col_')


def new_items():
    for n in NEW_ITEMS:
        o, c = get(n), get('Col_' + n)
        if not o or o.name not in bpy.data.collections[K.C06].objects:
            say(False, f'0D.6 {n} missing from 06')
            continue
        lo, hi = lbounds(o)
        mid = (lo + hi) / 2
        say(mid.length < .001 and c is not None and c.parent == o,
            f'0D.6 {n}: {T.tris(o)} tris, size {[round(v, 3) for v in hi - lo]}, origin {mid.length * 1000:.2f} mm off centre, Col_')
    say(get('Item_Spare_Chains') and T.tris(get('Item_Spare_Chains')) <= 600, '0D.6 chains <= 600 triangles')
    shared = [m.name for m in bpy.data.meshes if m.users > 1 and m.name.startswith(('Item_', 'Tool_', 'Part_Jack'))]
    say(not shared, f'0D.6 no mesh data shared between nodes {shared}')


def colliders():
    need = [f'Tool_Socket_{s}mm' for s in (10, 13, 17, 19)] + ['Tool_SparkPlugWrench', 'Tool_BottleJack_5T', 'Tool_FloorJack_Trolley']
    bad = [n for n in need if not (c := get('Col_' + n)) or c.parent != get(n)]
    say(not bad, f'0D.7 Col_ for sockets, plug wrench and both workshop jacks; missing {bad}')
    bad = []
    for c in (K.C06, K.C08):
        for o in bpy.data.collections[c].all_objects:
            if o.type == 'MESH' and o.name.startswith(('Tool_', 'Item_', 'Part_')) and not o.name.startswith('Part_FluidLevel_'):
                if not any(k.name.startswith('Col_') for k in o.children):
                    bad.append(o.name)
    say(not bad, f'0D.7 every Tool_/Item_/Part_ in 06 and 08 has a Col_ (fluid planes excepted); missing {bad}')
    bad = [o.name for o in bpy.data.collections['COL_Colliders'].all_objects
           if (o.matrix_basis - Matrix()).median_scale > 1e-6 or o.matrix_basis.translation.length > 1e-6
           or o.matrix_parent_inverse != Matrix()]
    say(not bad, f'0D.7 colliders have identity local transforms; {bad}')


def meshes():
    for c in (K.C06, K.C07, K.C08):
        objs = [o for o in bpy.data.collections[c].all_objects if o.type == 'MESH']
        bad = [o.name for o in objs if not o.data.uv_layers or not any(u.vector.length for u in o.data.uv_layers[0].uv)]
        say(not bad, f'0D.8 {c[:2]}: UVs on all {len(objs)} meshes; missing {bad}')
    bad = []
    for o in bpy.data.collections[K.C06].all_objects:
        if o.type != 'MESH' or o.name.startswith('Part_FluidLevel_'):
            continue
        skip = {i for i, m in enumerate(o.data.materials) if m.name == K.STAMP}
        bm = bmesh.new()
        bm.from_mesh(o.data)
        nm = sum(len(e.link_faces) > 2 for e in bm.edges)
        opened = sum(len(e.link_faces) == 1 and e.link_faces[0].material_index not in skip for e in bm.edges)
        zero = sum(f.calc_area() < 1e-10 for f in bm.faces)
        loose = sum(not v.link_faces for v in bm.verts)
        bm.free()
        inv = T.mesh_health(o)['inverted']
        if nm or opened or zero or loose or inv:
            bad.append((o.name, nm, opened, zero, loose, inv))
    say(not bad, f'06 meshes closed and clean, stamps and fluid planes excepted (name, non-manifold, open, zero, loose, inside-out) {bad}')
    bad = [(o.name, o.data.name) for o in bpy.data.objects if o.type == 'MESH' and not o.data.name.startswith(o.name)
           and o.users_collection[0].name in (K.C06, K.C07, K.C08, 'COL_Colliders')]
    say(not bad, f'mesh data names start with the object name {bad[:6]}')
    dup = [n for n, k in Counter(o.name.rsplit('.', 1)[0] for o in bpy.data.objects
                                 if o.name[:4] in ('Part', 'Tool', 'Item', 'Col_', 'Anch', 'Lamp')).items() if k > 1]
    say(not dup, f'node names unique {dup}')
    moved = {n: [round(v, 4) for v in T.world(get(n)).translation] for n, p in ORIGINS.items()
             if (T.world(get(n)).translation - V(p)).length > .0006}
    say(not moved, f'no existing origin moved ({len(ORIGINS)} checked) {moved}')
    x = T.world(get('Lamp_Wall_FluorescentT8')).translation
    say(x.xy.length > 1, f'0D.8 Lamp_Wall_FluorescentT8 off the scene origin, at {[round(v, 2) for v in x]}')
    all06 = sum(T.tris(o) for o in bpy.data.collections[K.C06].all_objects if o.type == 'MESH')
    cols = sum(T.tris(o) for o in bpy.data.collections['COL_Colliders'].all_objects
               if o.parent and o.parent.name in bpy.data.collections[K.C06].all_objects)
    say(all06 + cols <= 18000, f'06 triangles {all06} + {cols} in colliders = {all06 + cols} / 18000')


def run():
    results.clear()
    bpy.context.view_layer.update()
    for f in (anchors, jaws, lids, fits, containers, jacks, new_items, colliders, meshes):
        try:
            f()
        except Exception as e:
            import traceback
            traceback.print_exc()
            say(False, f'{f.__name__} raised {type(e).__name__}: {e}')
    print(f"== Phase 0D: {results['PASS']} PASS, {results['FAIL']} FAIL")
