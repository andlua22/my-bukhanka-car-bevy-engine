"""Phase 0A acceptance checks that Blender can answer. Prints PASS/FAIL per line."""
import math
import re
import bpy
from uaz_tools import *
from uaz_contours import S, s_of_y

EDITED = r'^Part_(Body_(MainShell|Door_F[LR]|CargoDoor_R|RearDoor_[LR]|Windshield|FrontGrille|SideGlass_\w+|FuelFlap_[LR]|Mirror_[LR]|' \
         r'Bumper_\w+|Plate_\w+|Headlight_[LR]|TurnSignal_[LR]|Taillight_[LR]|Wiper_[LR]|Dashboard|EngineDoghouse|RadiatorShroud|Seat_\w+|FloorMat_[LR]))$'


def line(ok, t):
    print('PASS' if ok else 'FAIL', t)


def run():
    O = bpy.data.objects
    sh = O['Part_Body_MainShell']
    n = 0
    for c in ('FL', 'FR', 'RL', 'RR'):
        o = O[f'Part_Wheel_Tire_{c}']
        M, p = world(o), world(O[f'Part_Wheel_Rim_{c}']).translation
        for body in [sh] + [O[k] for k in ('Part_Body_Door_FL', 'Part_Body_Door_FR', 'Part_Body_CargoDoor_R') if k in O]:
            for dz in (-.152, 0, .088):
                for st in ((-.56, -.3, 0, .3, .56) if c[0] == 'F' else (0,)):
                    X = Matrix.Translation(p + Vector((0, 0, dz))) @ Matrix.Rotation(st, 4, 'Z') @ Matrix.Translation(-p) @ M
                    k, b = overlaps(o, body, Ma=X)
                    n += k
                    if k:
                        print('   ', o.name, body.name, dz, st, k, b)
    line(n == 0, f'tyres clear of shell and doors at 3 heights, 5 steer angles ({n} pairs)')
    for a in ['Part_Frame_Ladder'] + [f'Part_Susp_Shock_{c}' for c in ('FL', 'FR', 'RL', 'RR')]:
        k, b = overlaps(O[a], sh)
        line(k == 0, f'{a} clear of shell {k} {b or ""}')
    # rays up through the doghouse opening must meet something mechanical before the shell
    dep = bpy.context.evaluated_depsgraph_get()
    T = {o.name: bvh(o)[0] for o in O if o.type == 'MESH' and o.name.startswith(('Part_UMZ417', 'Part_Drive', 'Part_Body_MainShell'))}
    bad = tot = 0
    for i in range(9):
        for j in range(12):
            q = Vector((-.33 + .57 * i / 8, -1.68 + .92 * j / 11, .30))
            h = [(d[3], k) for k, t in T.items() if (d := t.ray_cast(q, Vector((0, 0, 1))))[0] and d[0].z < 1.4]
            tot += 1
            if h and min(h)[1] == 'Part_Body_MainShell':
                bad += 1
    line(bad == 0, f'rays up through the doghouse opening: {bad}/{tot} hit the floor first')
    # with the doors open nothing may show the road under the floor
    t = bvh(sh)[0]
    bad = sum(t.ray_cast(Vector((-1.2, -.33 + .05 * i, .485 + .012 * k)), Vector((1, 0, 0)), .45)[0] is None for i in range(19) for k in range(21))
    line(bad == 0, f'cargo doorway closed below the floor: {bad} open rays')
    bad = 0
    for sg in (1, -1):
        for i in range(17):
            y = -1.79 + .01 * i
            xs = S(s_of_y(y, .55), .55).x
            for k in range(20):
                x = .66 + (xs - .008 - .66) * k / 19
                bad += t.ray_cast(Vector((sg * x, y, 1.0)), Vector((0, 0, -1)), .6)[0] is None
    line(bad == 0, f'cab steps closed out to the skin: {bad} open rays')
    w = O['Part_Body_SteeringWheel']
    k = sum(overlaps(w, sh, Ma=world(w) @ Matrix.Rotation(math.radians(30 * i), 4, 'Z'))[0] for i in range(12))
    line(k == 0, f'steering wheel turns clear of the shell ({k} pairs)')
    for n, d in (('L', 'FR'), ('R', 'FL')):
        c, d = O['Part_Door_WindowCrank_' + n], O['Part_Body_Door_' + d]
        base = overlaps(c, d)[0]
        k = max(overlaps(c, d, Ma=world(c) @ Matrix.Rotation(math.radians(15 * i), 4, 'X'))[0] for i in range(24))
        line(c.parent == d and k <= base + 12, f'{c.name} hangs on its door and turns clear (seat {base}, worst {k} pairs)')
    bad = [o.name for o in bpy.data.collections['04_Body_Bukhanka'].all_objects
           if o.type == 'MESH' and o.name.startswith('Part_') and not o.data.uv_layers]
    line(not bad, f'every visible part of module 04 has UVs; without: {bad}')
    # doors through their whole swing against the shell
    for k, a in (('Door_FL', 1.22), ('Door_FR', -1.22), ('CargoDoor_R', 1.40), ('RearDoor_L', 1.85), ('RearDoor_R', -1.85)):
        o = O['Part_Body_' + k]
        M, worst = world(o), 0
        for sign in (1, -1):  # the opening sense is the one that leaves the shell
            c = sum(overlaps(o, sh, Ma=M @ Matrix.Rotation(sign * abs(a) * f / 20, 4, 'Z'))[0] for f in range(21))
            worst = c if sign == 1 else min(worst, c)
        line(worst == 0, f'{k} swings clear of the shell ({worst} pairs in 21 poses)')
    for o in sorted((o for o in O if o.type == 'MESH' and re.match(EDITED, o.name)), key=lambda o: o.name):
        r = mesh_health(o)
        glass = 'Glass' in o.name or 'Windshield' in o.name or 'Door' in o.name or 'light' in o.name or 'Signal' in o.name
        ok = not (r['ngon'] or r['loose'] or r['nonman'] or r['zero'] or r['inverted'] or not r['uv'] or (r['open'] and not glass))
        line(ok, f'{o.name} {r}')
    for k, v in tri_report().items():
        line(v[2] == 'OK' or k == '01', f'tris {k} {v}')
    bad = [o.name for o in O if o.name.startswith('Col_') and any(abs((o.matrix_parent_inverse @ o.matrix_basis)[i][j] - (i == j)) > 1e-5
                                                                     for i in range(4) for j in range(4))]
    line(not bad, f'colliders with identity transform; off: {bad}')
    bad = [o.name for o in O if o.type == 'MESH' and o.name.startswith('Part_') and not o.data.name.startswith(o.name)]
    line(not bad, f'mesh data named after its object; off: {bad}')
    bad = [o.name for o in O if re.search(r'\.\d{3}$', o.name)]
    line(not bad, f'no .001 names: {bad}')
