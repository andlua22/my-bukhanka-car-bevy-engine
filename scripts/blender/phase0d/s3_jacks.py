"""0D.4: two-stage bottle jacks.  0D.8: Lamp_Wall_FluorescentT8 off the scene origin (UVs are made in s5).

The saddle keeps its rest height; the inner stage is a ram plus the extension screw under the saddle, so the
game can move piston by `lift` and sleeve by `lift / 2`."""
import bpy
from mathutils import Vector as V

import kit as K
import uaz_tools as T

# world heights at rest: stage bottom, ram top, sleeve top (the body top is .185 / .234)
JACKS = {
    '2T': dict(body='Tool_BottleJack', piston='Part_Jack_Piston', sleeve='Part_Jack_Sleeve', coll=K.C06,
               ram=((.024, .189), .0182), screw=(.0105, .243), sleeve_z=(.022, .186), sleeve_r=(.019, .025), lift=.28,
               old=((-.021, -.021, -.0005), (.021, .021, .1245)), chrome='MAT_Tool_Chrome_Worn', steel='MAT_Tool_Steel_Forged'),
    '5T': dict(body='Tool_BottleJack_5T', piston='Part_Jack_Piston_5T', sleeve='Part_Jack_Sleeve_5T', coll=K.C08,
               ram=((.024, .236), .0218), screw=(.015, .301), sleeve_z=(.022, .235), sleeve_r=(.0227, .030), lift=.38,
               old=((-.026, -.026, -.105), (.026, .026, .075)), chrome='MAT_Jack_Chrome', steel='MAT_Jack_SteelDark'),
}


def jack(j):
    p = bpy.data.objects[j['piston']]
    org = T.world(p).translation
    local = lambda z: z - org.z
    (z0, z1), r = j['ram']
    rs, ztop = j['screw']
    g = K.Geo()
    g.cyl((0, 0, local(z0)), (0, 0, local(z1)), r, 18, j['chrome'])
    g.cyl((0, 0, local(z1 - .002)), (0, 0, local(ztop)), rs, 10, j['steel'])
    K.write(p, g, drop=K.find_shells(p, *j['old']))
    s = K.new_mesh(j['sleeve'], j['coll'], org, parent=j['body'])
    g = K.Geo()
    a, b = (local(z) for z in j['sleeve_z'])
    ri, ro = j['sleeve_r']
    prof = [(ri, a), (ro - .0012, a), (ro - .0012, b - .006), (ro, b - .006), (ro, b), (ri, b)]     # tube with a wiper collar
    ids = [g.pts(K.circle((0, 0, z), (0, 0, 1), r_, 16)) for r_, z in prof]
    for k, (lo, hi) in enumerate(zip(ids, ids[1:] + ids[:1])):
        g.band(lo, hi, j['steel'] if k in (2, 3, 4) else j['chrome'])
    K.write(s, g)


def run():
    for j in JACKS.values():
        jack(j)
    bpy.data.objects['Lamp_Wall_FluorescentT8'].location = V((-3.0, 0.0, 1.05))
    bpy.context.view_layer.update()
    for n in ('Part_Jack_Piston', 'Part_Jack_Sleeve'):
        K.box_uv(bpy.data.objects[n], 6.0)
