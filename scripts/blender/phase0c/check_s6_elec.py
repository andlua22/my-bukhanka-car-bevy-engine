"""Acceptance checks of s6_elec: fastener library (0C.1), terminals (0C.8), module 05 bolts, holes, colliders."""
import json
import struct
import tempfile

import bpy
from mathutils import Matrix, Vector

import uaz_tools as T
import s6_elec as S

WIRED = ('01_Frame_Suspension', '02_Engine_UMZ417', '03_Transmission_Drivetrain')
MESHES = ('01_Frame_Suspension', '02_Engine_UMZ417', '03_Transmission_Drivetrain', '04_Body_Bukhanka', '05_Wiring_Electrical')


def say(ok, msg):
    print('PASS' if ok else 'FAIL', 's6', msg)


def glb_json(path):
    d = open(path, 'rb').read()
    return json.loads(d[20:20 + struct.unpack('<I', d[12:16])[0]])


def library():
    coll = bpy.data.collections['00_Fasteners_Library']
    got = sorted(o.name for o in coll.all_objects)
    say(got == sorted(S.LIBRARY), f'library holds exactly the 7 prototypes {got}')
    bad = [n for n in S.LIBRARY for o in [bpy.data.objects.get(n)] if o is None or o.type != 'MESH' or
           o.data.name != n or o.parent or (T.world(o) - Matrix()).to_translation().length > 1e-6 or o.matrix_basis != Matrix()]
    say(not bad, f'prototypes link the mesh of the same name, at the origin; wrong {bad}')
    # every fastener in the modules uses its own mesh or one of the library's
    stray = [o.name for c in MESHES for o in bpy.data.collections[c].all_objects
             if o.type == 'MESH' and o.name.startswith(('Bolt_', 'Hose_Clamp', 'Lug_Nut', 'U_Bolt'))
             and o.data.name != o.name and o.data.name not in S.LIBRARY]
    say(not stray, f'fasteners share only library meshes; other {stray[:8]}')
    if any(n not in bpy.data.objects for n in S.LIBRARY):
        say(False, 'fasteners.glb not exported: prototypes are missing')
        return
    with tempfile.TemporaryDirectory() as tmp:
        j = glb_json(S.export_fasteners(tmp))
    nodes = sorted(n['name'] for n in j['nodes'])
    pairs = [n['name'] for n in j['nodes'] if 'mesh' not in n or j['meshes'][n['mesh']]['name'] != n['name']
             or n.keys() & {'translation', 'rotation', 'scale', 'children'}]
    tris = {m['name']: sum(j['accessors'][p['indices']]['count'] // 3 for p in m['primitives']) for m in j['meshes']}
    say(nodes == sorted(S.LIBRARY) and not pairs and all(tris.values()),
        f'fasteners.glb exports 7 nodes with meshes of the same names {tris}; wrong {pairs}')


def wiring():
    left = [n for n in S.OLD_CONNS if n in bpy.data.objects]
    left += [o.name for c in WIRED for o in bpy.data.collections[c].all_objects if o.name.startswith('Conn_')]
    say(not left, f'no Conn_* left in 01-03 {left}')
    conns = sorted((o for o in bpy.data.collections['05_Wiring_Electrical'].all_objects if o.name.startswith('Conn_')),
                   key=lambda o: o.name)
    say(len(conns) == 22, f'05 keeps {len(conns)} / 22 Conn_*')
    term = S.terminals()
    off = {o.name: round((T.world(o).translation - term[o.name][1]).length * 1000, 2) for o in conns if o.name in term}
    bad = {n: v for n, v in off.items() if v > 1}
    say(len(off) == len(conns) and not bad, f'{len(off) - len(bad)}/{len(conns)} Conn_* within 1 mm of the terminal '
        f'(worst {max(off.values(), default=0)} mm); off {bad}')
    far = {}
    for o in conns:
        owner = bpy.data.objects[term[o.name][0]]
        tree = T.bvh(owner)[0]
        M = T.world(o)
        d = min(tree.find_nearest(M @ v.co)[3] for v in o.data.vertices)
        if d > .005:
            far[o.name] = round(d * 1000, 1)
    say(not far, f'every plug body reaches its owner (within 5 mm) {far}')


def bolts():
    socks = [o for o in bpy.data.collections['05_Wiring_Electrical'].all_objects if o.name.startswith('Socket_Bolt_')]
    say(len(socks) == 9, f'05 has {len(socks)} / 9 bolt sockets')
    bad = {s.name: T.hole_test(s)[1].get('why') for s in socks if not T.hole_test(s)[0]}
    say(not bad, f'holes {len(socks) - len(bad)}/{len(socks)} {bad}')
    gap = {s.name: round((T.head_gap(s) or 0) * 1000, 3) for s in socks}
    say(all(abs(g) <= 1 for g in gap.values()), f'head gaps within 1 mm (worst {max(map(abs, gap.values()))} mm)')
    # room for a wrench: nothing within 25 mm above the head
    trees = [(o.name, T.bvh(o)[0]) for c in MESHES for o in bpy.data.collections[c].all_objects
             if o.type == 'MESH' and o.name.startswith(('Part_', 'Hose_'))]
    blocked = {}
    for s in socks:
        M = T.world(s)
        p, a = M.translation, M.col[2].xyz.normalized()
        for n, t in trees:
            hit = t.ray_cast(p + a * .008, a, .025)
            if hit[0]:
                blocked[s.name] = (n, round((hit[0] - p).length * 1000, 1))
    say(not blocked, f'nothing stands on a bolt head (25 mm) {blocked}')


def parts():
    for n in S.ELEC_PARTS:
        o = bpy.data.objects[n]
        h = T.mesh_health(o)
        say(not any(h[k] for k in ('ngon', 'loose', 'nonman', 'open', 'zero', 'inverted')) and h['uv'], f'{n} mesh clean {h}')
        c = bpy.data.objects.get('Col_' + n[len('Part_'):])
        if c is None or c.parent != o:
            say(False, f'{n} has no Col_ child')
            continue
        box = lambda ob: [f(v[k] for v in [T.world(ob) @ x.co for x in ob.data.vertices]) for f in (min, max) for k in range(3)]
        err = max(abs(a - b) for a, b in zip(box(o), box(c))) * 1000
        ident = c.matrix_basis == Matrix() and c.matrix_parent_inverse == Matrix()
        h = T.mesh_health(c)
        say(ident and err <= 1 and not h['loose'] and not h['open'],
            f'{c.name} identity local transform, matches the part size (max {err:.2f} mm), closed')
    # the ears and the longer hold-down bar stay clear of everything else
    others = [o for c in MESHES for o in bpy.data.collections[c].all_objects
              if o.type == 'MESH' and o.name.startswith('Part_')]
    hit = {}
    for n, mine in (('Part_Elec_Battery_12V', 'BatFloor'), ('Part_Elec_VoltageRegulator', 'VoltReg')):
        o = bpy.data.objects[n]
        for s in (c for c in o.children if mine in c.name):
            p = T.world(s).translation
            pts = [p + Vector((x, y, z)) for x in (-.008, .008) for y in (-.008, .008) for z in (-.008, .008)]
            lo = [min(q[k] for q in pts) for k in range(3)]
            hi = [max(q[k] for q in pts) for k in range(3)]
            for b in others:
                if b == o or b.name in ('Part_Body_MainShell', n):
                    continue
                M = T.world(b)
                vs = [M @ v.co for v in b.data.vertices]
                if any(all(lo[k] <= v[k] <= hi[k] for k in range(3)) for v in vs):
                    hit[s.name] = b.name
    say(not hit, f'no other part inside the new mounting ears {hit}')
    n, budget, _ = T.tri_report()['05']
    say(n <= budget, f'05 triangles {n} / {budget}')


def run():
    bpy.context.view_layer.update()
    library()
    wiring()
    bolts()
    parts()
