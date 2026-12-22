"""0A.1 reference planes, 0A.2 collider transforms."""
import math
import bpy
from mathutils import Matrix

REFS = {'Ref_BP_Side': (5.610, (2.40, .040, .778), None), 'Ref_BP_Front': (2.724, (.052, -3.10, .891), None),
        'Ref_BP_Rear': (2.682, (-.071, 3.10, .862), None), 'Ref_BP_Top': (5.103, (.051, -.047, -.02), math.pi / 2)}


def run():
    for n, (size, loc, rz) in REFS.items():
        o = bpy.data.objects[n]
        o.empty_display_size, o.location = size, loc
        if rz is not None:
            o.rotation_euler.z = rz
        o.data.filepath = '//../../references/uaz_bp_%s.png' % n.rsplit('_', 1)[1].lower()
    fixed = []
    for o in bpy.data.collections['COL_Colliders'].all_objects:
        if (o.name.startswith('Col_Body_') and o.name != 'Col_Body_MainShell') or o.name == 'Col_Lever_Handbrake':
            o.matrix_parent_inverse = Matrix()
            o.matrix_basis = Matrix()
            fixed.append(o.name)
    print('collider transforms reset:', len(fixed))
