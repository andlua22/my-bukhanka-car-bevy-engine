"""Phase 0B acceptance: module-wide mesh checks, then each step's own check_b*.py, then the Phase 0A checks."""
import importlib
import json
import os
import re
import sys

import bpy
from uaz_tools import *

HERE = os.path.dirname(os.path.abspath(__file__))


def line(ok, t):
    print('PASS' if ok else 'FAIL', t)


def fastener_meshes():
    """Node names of assets/models/fasteners.glb (the JSON chunk follows the 12-byte header)."""
    with open(os.path.join(ROOT, 'assets', 'models', 'fasteners.glb'), 'rb') as f:
        head = f.read(20)
        doc = json.loads(f.read(int.from_bytes(head[12:16], 'little')))
    return {n['name'] for n in doc['nodes'] if 'mesh' in n}


def run():
    bad = []
    for o in bpy.data.collections['04_Body_Bukhanka'].all_objects:
        if o.type == 'MESH':
            h = mesh_health(o)
            if h['ngon'] or h['loose'] or h['nonman']:
                bad.append((o.name, h['ngon'], h['loose'], h['nonman']))
    line(not bad, f'module 04: no n-gons, loose verts or non-manifold edges; bad: {bad[:6]} ({len(bad)})')
    bad = [o.name for o in bpy.data.collections['04_Body_Bukhanka'].all_objects
           if o.type == 'MESH' and o.name.startswith('Part_') and not o.data.uv_layers]
    line(not bad, f'module 04 parts have UVs; without: {bad}')
    # same rule as mesh_names_start_with_the_node_name: a fastener may also share a mesh of the fastener library
    library = fastener_meshes()
    bad = [f'{o.name}: {o.data.name}' for c in ('01_Frame_Suspension', '03_Transmission_Drivetrain', '04_Body_Bukhanka',
                                              '05_Wiring_Electrical')
           for o in bpy.data.collections[c].all_objects
           if o.type == 'MESH' and not o.data.name.startswith(o.name)
           and not (o.name.startswith(('Bolt_', 'Lug_Nut_', 'U_Bolt_', 'Hose_Clamp')) and o.data.name in library)]
    line(not bad, f'mesh data of modules 01, 03, 04, 05 named after its object; off: {bad[:5]} ({len(bad)})')
    for f in sorted(os.listdir(HERE)):
        if re.match(r'check_b\d.*\.py$', f):
            importlib.import_module(f[:-3]).run()
    sys.path.append(os.path.join(os.path.dirname(HERE), 'phase0a'))
    spec = importlib.util.spec_from_file_location('accept0a', os.path.join(os.path.dirname(HERE), 'phase0a', 'accept.py'))
    a = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(a)
    a.run()
