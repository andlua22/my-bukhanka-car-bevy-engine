"""Phase 0B runner.  blender -b IN.blend -P phase0b/build.py -- OUT.blend [step ...] [--accept] [--export DIR]

IN is the finished Phase 0A file (kept as assets/models/uaz452_master_pre0B.blend). Steps run in the order given
(default: all present; none when OUT is `-`, to check or export a finished file)."""
import importlib
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path[:0] = [HERE, os.path.dirname(HERE)]
STEPS = [s for s in ('b1_dash', 'b2_doors', 'b3_body', 'b4_steer') if os.path.exists(os.path.join(HERE, s + '.py'))]
import bpy  # noqa: E402

a = sys.argv[sys.argv.index('--') + 1:]
out, rest = a[0], a[1:]
exp = rest[rest.index('--export') + 1] if '--export' in rest else None
steps = [s for s in rest if not s.startswith('--') and s != exp]
for s in steps or ([] if out == '-' else STEPS):
    print('== step', s)
    importlib.import_module(s).run()
    bpy.context.view_layer.update()
if '--accept' in rest:
    importlib.import_module('accept').run()
if out != '-':
    bpy.ops.wm.save_as_mainfile(filepath=os.path.abspath(out), copy=True)
if exp:
    from uaz_tools import export_module
    for k in ('01', '03', '04', '05'):
        print('export', export_module(k, exp))
