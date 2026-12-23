"""Acceptance checks for 0C step 5 (module 04). accept.py runs run()."""
import re

import bmesh
import bpy
from mathutils import Matrix, Vector

import uaz_tools as T

O = bpy.data.objects
NOT_PART = 'Part_Body_MainShell'


def say(ok, msg):
    print('PASS' if ok else 'FAIL', 's5:', msg)


def module():
    return list(bpy.data.collections['04_Body_Bukhanka'].all_objects)


def bounds(o):
    M = T.world(o)
    P = [M @ v.co for v in o.data.vertices]
    return [Vector([f(p[i] for p in P) for i in range(3)]) for f in (min, max)]


def run():
    bpy.context.view_layer.update()
    objs = module()
    n = T.tri_report()['04'][0]
    say(n <= 60000, f'module 04 triangles {n} / 60000')

    socks = [o for o in objs if o.name.startswith('Socket_Bolt_')]
    bad = [s.name for s in socks if not T.hole_test(s)[0]]
    say(len(socks) >= 74 and not bad, f'holes {len(socks) - len(bad)}/{len(socks)} {bad[:8]}')
    gaps = {s.name: round(g * 1000, 2) for s in socks for g in [T.head_gap(s)] if g is None or abs(g) > .001}
    say(not gaps, f'head-seat gap <= 1 mm; off {gaps}')

    # nothing but the shell's own plate is under the front seats: no shank tip may come out below it
    shell = T.bvh(O['Part_Body_MainShell'])[0]
    out = []
    for s in socks:
        if not s.name.startswith('Socket_Bolt_M8_Seat_'):
            continue
        b = s.children[0]
        M = T.world(b)
        tips = [M @ v.co for v in b.data.vertices if v.co.z < -.001]
        if any(shell.ray_cast(p, Vector((0, 0, -1)), .03)[0] is None for p in tips):
            out.append(s.name)
    say(not out, f'seat bolt tips stay inside the tub plate; showing below: {out}')

    for sock in ('Socket_Bolt_M6_CabinLamp', 'Socket_Bolt_M6_CabinLampRear'):
        s = O[sock]
        M = T.world(s)
        head = M.translation + Vector((0, 0, -.006))      # just under the head, seen from below
        down = shell.ray_cast(head, Vector((0, 0, -1)), .2)[0]
        up = shell.ray_cast(M.translation + Vector((0, 0, .0001)), Vector((0, 0, 1)), .02)
        ok = (M.to_3x3() @ Vector((0, 0, 1))).z < -.99 and down is None and up[0] is not None and up[3] >= .0045
        say(ok, f'{sock} hangs head down under the roof lining (room for the ear {(up[3] or 0) * 1000:.1f} mm)')

    key, ign = O['Part_Switch_IgnitionKey'], O['Socket_Bolt_M6_IgnSw']
    below = T.world(key).translation.z - T.world(ign).translation.z
    say(ign.parent == key and .015 <= below <= .04, f'ignition screw stays a child of the key, {below * 1000:.0f} mm below it')
    say(all(O[f'Socket_Bolt_M6_FoldTable_{x}'].parent.name == 'Part_Body_FoldingTable' for x in 'LR'),
        'table pivot screws stay children of the table')
    holed = []
    for x in 'LR':      # the head rests on the hanger (shell); the table's own ear is drilled too
        s = O[f'Socket_Bolt_M6_FoldTable_{x}']
        kept = s.get('hole_part')
        s['hole_part'] = 'Part_Body_FoldingTable'
        holed.append(T.hole_test(s)[0])
        if kept is None:
            del s['hole_part']
        else:
            s['hole_part'] = kept
    say(all(holed), f'both ears of the folding table have their own pivot hole {holed}')

    parts = [o for o in objs if o.type == 'MESH' and o.name.startswith('Part_') and o.name != NOT_PART]
    missing = [o.name for o in parts if not any(c.name == 'Col_' + o.name[5:] for c in o.children)]
    say(not missing, f'every Part of 04 has its Col_ ({len(parts)} parts); missing {missing}')
    cols = [c for o in objs for c in o.children if c.name.startswith('Col_')]
    wrong = []
    for c in cols:
        bm = bmesh.new()
        bm.from_mesh(c.data)
        bm.normal_update()
        convex = all((v.co - f.verts[0].co).dot(f.normal) < 2e-3 for f in bm.faces for v in bm.verts)
        closed = all(len(e.link_faces) == 2 for e in bm.edges) and all(v.link_faces for v in bm.verts) and bm.faces
        bm.free()
        local = c.matrix_parent_inverse @ c.matrix_basis
        identity = max(abs(local[i][j] - Matrix()[i][j]) for i in range(4) for j in range(4)) < 1e-5
        if not (convex and closed and identity and c.data.name.startswith(c.name)
                and 'COL_Colliders' in [x.name for x in c.users_collection]):
            wrong.append((c.name, convex, bool(closed), identity))
    say(not wrong, f'{len(cols)} proxies closed, convex, identity, in COL_Colliders; wrong {wrong[:6]}')
    size = {}
    new = re.compile(r'Headlight|Windshield|GloveboxLid|Mirror|FloorMat|Pedal|TurnSignal|Taillight|FuelTankSelector|'
                     r'CabinLamp|Choke|GrabHandle|Switch|Latch|Wiper|SunVisor|WindowCrank|Needle|Door_Glass')
    for o in parts:
        c = O.get('Col_' + o.name[5:])
        if c is None or not new.search(o.name):
            continue
        (a, b), (p, q) = bounds(o), bounds(c)
        d = max(max(abs(a[i] - p[i]), abs(b[i] - q[i])) for i in range(3))
        if d > .008:
            size[o.name] = round(d * 1000, 1)
    say(not size, f'new proxies match their part within 8 mm; off {size}')

    for side, sign in (('L', -1), ('R', 1)):
        a, flap = O.get('Anchor_FuelFiller_' + side), O['Part_Body_FuelFlap_' + side]
        lo, hi = bounds(flap)
        ok = a is not None and T.world(a).translation.x * sign > 0 and (T.world(a).translation - (lo + hi) / 2).length < .02
        say(ok, f'Anchor_FuelFiller_{side} at its flap on the {"-X" if sign < 0 else "+X"} side')

    sick = {}
    for o in objs:
        if o.type != 'MESH' or not o.name.startswith(('Part_', 'Leg_')):
            continue
        h = T.mesh_health(o)
        worst = {k: h[k] for k in ('ngon', 'loose', 'nonman', 'zero', 'inverted') if h[k]}
        if o.name == NOT_PART and h['open']:
            worst['open'] = h['open']
        if worst or not o.data.has_custom_normals and o.name in (NOT_PART, 'Part_Body_Dashboard'):
            sick[o.name] = worst or 'hand-set normals lost'
    say(not sick, f'meshes clean (no ngons, loose, non-manifold, zero or inverted); {sick}')
