"""Phase 0A runner.  blender -b IN.blend -P phase0a/build.py -- OUT.blend [step ...] [--export DIR] [--accept]

Steps run in the order given (default: all; none when OUT is `-`, to check or export a finished file). Each step is a module of this folder with run()."""
import importlib
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path[:0] = [HERE, os.path.dirname(HERE)]
STEPS = ['a1_refs', 'a2_shell', 'a3_doors', 'a4_front', 'a5_lamps', 'a6_sides', 'a7_chassis']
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
    for k in ('01', '02', '03', '04', '05'):
        print('export', export_module(k, exp))
