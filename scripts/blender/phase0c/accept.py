"""Phase 0C acceptance: whole-model checks, then every check_s<N>.py. Prints PASS / FAIL lines."""
import importlib
import os
import traceback
from collections import Counter

import bpy

import uaz_tools as T

HERE = os.path.dirname(os.path.abspath(__file__))
MODS = ('01', '02', '03', '04', '05')


def say(ok, msg):
    print('PASS' if ok else 'FAIL', msg)


def run():
    bpy.context.view_layer.update()
    say(T.control_plate(), 'hole_test control plate (plate with a hole passes, plate without fails)')
    for k in MODS:
        objs = list(bpy.data.collections[T.MODULES[k][0]].all_objects)
        socks = [o for o in objs if o.name.startswith('Socket_Bolt_')]
        holed = [s for s in socks if T.needs_hole(s)]
        bad = [s.name for s in holed if not T.hole_test(s)[0]]
        say(not bad, f'{k} holes {len(holed) - len(bad)}/{len(holed)} (sockets {len(socks)}) missing {bad[:12]}')
        gaps = {s.name: round(g * 1000, 2) for s in socks for g in [T.head_gap(s)] if g is not None and abs(g) > .001}
        say(not gaps, f'{k} head-seat gap <= 1 mm; off {len(gaps)} {dict(list(gaps.items())[:12])}')
        nocol = [o.name for o in objs if o.type == 'MESH' and o.name.startswith('Part_') and o.name != 'Part_Body_MainShell'
                 and not any(c.name.startswith('Col_') for c in o.children)]
        say(not nocol, f'{k} every Part has a Col_; missing {nocol[:12]}')
    for k, (n, budget, _) in T.tri_report().items():
        if k in MODS:
            say(n <= budget, f'{k} triangles {n} / {budget}')
    dup = [n for n, c in Counter(o.name.rsplit('.', 1)[0] for o in bpy.data.objects
                                 if o.name[:4] in ('Part', 'Sock', 'Bolt', 'Col_', 'Anch')).items() if c > 1]
    say(not dup, f'no duplicate node names {dup[:12]}')
    for m in sorted(f[:-3] for f in os.listdir(HERE) if f.startswith('check_') and f.endswith('.py')):
        print('==', m)
        try:    # one module that raises must not hide the rest or stop build.py from saving
            importlib.import_module(m).run()
        except Exception as e:
            traceback.print_exc()
            say(False, f'{m} raised {type(e).__name__}: {e}')
