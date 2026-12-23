"""0D.6: Item_FootPump and the shelf spares.  Spares are light copies (own mesh data) of parts in modules 01-05,
kept in the part's local axes, origin at the centre of the bounds."""
import math

import bmesh
import bpy
from mathutils import Matrix, Vector as V

import kit as K

LAYOUT = {  # floor position (x, y) in the .blend; z is set so the item stands on the floor
    'Item_Spare_AirFilter': (5.2, -.85), 'Item_Spare_OilFilter': (5.2, -.55), 'Item_Spare_FuelFilter': (5.2, -.34),
    'Item_Spare_SparkPlug': (5.2, -.16), 'Item_Spare_Rotor': (5.2, -.02), 'Item_Spare_Piston': (5.2, .16),
    'Item_Spare_ConRod': (5.2, .36), 'Item_Spare_VBelt': (5.65, -.72), 'Item_Spare_Chains': (5.65, -.2),
    'Item_FootPump': (5.65, .25), 'Item_Spare_Tire_Summer': (6.15, -.85), 'Item_Spare_Tire_Winter': (6.15, 0.0),
    'Item_Spare_Tire_Studded': (6.15, .85),
}


def item(name):
    return K.new_mesh(name, K.C06)


def copy_of(name, src, keep=None, ratio=None):
    """Own copy of a part's mesh; keep = shell filter (lo, hi, material names) -> bool."""
    s = bpy.data.objects[src]
    o = bpy.data.objects.new(name, s.data.copy())
    o.data.name = name
    bpy.data.collections[K.C06].objects.link(o)
    if keep:
        bm = bmesh.new()
        bm.from_mesh(o.data)
        gone = []
        for sh in K.shells(bm):
            lo, hi = K.bbox(v.co for f in sh for v in f.verts)
            if not keep(lo, hi, {o.data.materials[f.material_index].name for f in sh}):
                gone += sh
        bmesh.ops.delete(bm, geom=gone, context='FACES')
        bm.to_mesh(o.data)
        bm.free()
    if ratio:
        m = o.modifiers.new('dec', 'DECIMATE')
        m.ratio = ratio
        dg = bpy.context.evaluated_depsgraph_get()
        me = bpy.data.meshes.new_from_object(o.evaluated_get(dg))
        o.modifiers.clear()
        old, o.data = o.data, me
        bpy.data.meshes.remove(old)
        me.name = name
    K.write(o)
    return o


def air_filter():
    """Same ring as Part_UMZ417_AirFilter_Element with fewer segments and pleats."""
    src = bpy.data.objects['Part_UMZ417_AirFilter_Element']
    rad = lambda m: [math.hypot(v.co.x, v.co.y) for p in src.data.polygons if src.data.materials[p.material_index].name == m
                     for v in (src.data.vertices[i] for i in p.vertices)]
    seal, paper = rad('MAT_UMZ_FilterSeal_Orange'), rad('MAT_UMZ_FilterPaper_Yellow')
    so, si, po, pi = max(seal), min(seal), max(paper), min(paper)
    o = item('Item_Spare_AirFilter')
    g = K.Geo()
    ring = lambda r, z, n=16: K.circle((0, 0, z), (0, 0, 1), r, n)
    for z0, z1 in ((0, .008), (.068, .076)):
        ids = [g.pts(l) for l in (ring(si, z0), ring(so, z0), ring(so, z1), ring(si, z1))]
        for a, b in zip(ids, ids[1:] + ids[:1]):
            g.band(a, b, 'MAT_UMZ_FilterSeal_Orange')

    def pleats(z):
        return [V(((po if k % 2 == 0 else po - .009) * math.cos(k * math.pi / 16),
                   (po if k % 2 == 0 else po - .009) * math.sin(k * math.pi / 16), z)) for k in range(32)]
    m = 'MAT_UMZ_FilterPaper_Yellow'
    ids = [g.pts(l) for l in (pleats(.007), pleats(.069))]
    g.band(ids[0], ids[1], m)
    ids2 = [g.pts(l) for l in (ring(pi, .007), ring(pi, .069))]
    g.band(ids2[1], ids2[0], m)
    for a, b in ((ids[1], ids2[1]), (ids2[0], ids[0])):     # rims hidden by the seals: close the shell
        g.cap([a, b], m)
    K.write(o, g)
    return o


def tyre(name, kind):
    """One closed surface of revolution.  Summer: two circumferential grooves.  Winter: V shaped lateral grooves.
    Studded: straight blocks, left and right half a pitch apart, with studs."""
    src = bpy.data.objects['Part_Wheel_Tire_FL']
    rr = [math.hypot(v.co.y, v.co.z) for v in src.data.vertices]
    Rmax, Ri, w = max(rr), min(rr), max(abs(v.co.x) for v in src.data.vertices)
    rubber, tread, stud = 'MAT_UAZ_Tire_Rubber', 'MAT_UAZ_Tire_Tread', 'MAT_UAZ_Steel_Zinc'
    mid = (Ri + Rmax) / 2
    if kind == 'summer':
        R, low = Rmax - .004, Rmax - .022
        face = [(R, -.74), (R, -.4), (low, -.3), (R, -.2), (R, .2), (low, .3), (R, .4), (R, .74)]
        n, stations = 18, [(k / 18, False) for k in range(18)]
        p = 2 * math.pi
    else:
        R, low = (Rmax, Rmax - .019) if kind == 'winter' else (Rmax - .003, Rmax - .022)
        xs = (-.74, 0, .74) if kind == 'winter' else (-.74, -.05, .05, .74)
        face = [(R, x) for x in xs]
        n = 11
        p = 2 * math.pi / n
        stations = [((k + f), f > .8) for k in range(n) for f in (0, .76, .88)]
    nface = len(face)
    prof = [(Ri, -.6), (mid, -1.0), (R - .036, -.95)] + face + [(R - .036, .95), (mid, 1.0), (Ri, .6)]

    def skew(x):
        x = max(-.74, min(.74, x))
        if kind == 'winter':
            return .85 * p * abs(x) / .74
        return (p / 2 if x > 0 else 0.0) if kind == 'studded' else 0.0

    def at(r, x, a):
        return V((x, r * math.cos(a), r * math.sin(a)))
    o = item(name)
    g = K.Geo()
    loops = []
    for t, groove in stations:
        a = t * p if kind != 'summer' else t * 2 * math.pi
        loop = []
        for k, (r, x) in enumerate(prof):
            on_tread = 2 <= k <= 3 + nface       # shoulders and tread follow the pattern, the sidewall does not
            is_face = 3 <= k < 3 + nface
            loop.append(at(low if groove and is_face else r, x * w, a + (skew(x) if on_tread else 0)))
        loops.append(g.pts(loop))
    for a, b in zip(loops, loops[1:] + loops[:1]):
        for k in range(len(prof)):
            j = (k + 1) % len(prof)
            g.face((a[k], a[j], b[j], b[k]), tread if 3 <= k < 2 + nface else rubber)
    if kind == 'studded':
        for k in range(n):
            for x in (-.42, .42):
                a = (k + .38) * p + skew(x)
                r = R * math.cos(.38 * p)        # middle of the flat block
                d = .0095
                base = g.pts([at(r - .002, x * w - d, a), at(r - .002, x * w, a - d / r), at(r - .002, x * w + d, a),
                              at(r - .002, x * w, a + d / r)])
                tip = g.pts([at(r + .0085, x * w, a)])[0]
                for i in range(4):
                    g.face((base[i], base[(i + 1) % 4], tip), stud)
                g.face(base[::-1], stud)
    K.write(o, g)
    return o


def piston():
    """Part_UMZ417_Piston_1 redrawn light: same crown, skirt and diameter, the three ring grooves as dark bands."""
    src = bpy.data.objects['Part_UMZ417_Piston_1']
    P = [v.co for v in src.data.vertices]
    R, z0, z1 = .044, min(p.z for p in P), max(p.z for p in P)
    alu, iron = 'MAT_UMZ_Aluminum_Machined', 'MAT_UMZ_CastIron_Dark'
    zs = [z0, .0245, .0275, .0305, .0335, .0365, .0395, z1]
    o = item('Item_Spare_Piston')
    g = K.Geo()
    ids = [g.pts(K.circle((0, 0, z), (0, 0, 1), R, 16)) for z in zs]
    for k, (a, b) in enumerate(zip(ids, ids[1:])):
        g.band(a, b, iron if k % 2 else alu)
    g.cap([ids[0]], iron)
    g.cap([ids[-1]], alu)
    for s in (-1, 1):                                   # gudgeon pin ends
        g.cyl((0, s * .0425, -.006), (0, s * .0445, -.006), .0115, 10, 'MAT_UMZ_Steel_Forged')
    K.write(o, g)
    return o


def chains():
    o = item('Item_Spare_Chains')
    g, m = K.Geo(), 'MAT_Tool_Steel_Forged'

    def link(c, yaw, tilt):
        M = Matrix.Translation(c) @ Matrix.Rotation(yaw, 4, 'Z') @ Matrix.Rotation(tilt, 4, 'X')
        path = [M @ V(p) for p in ((-.043, 0, 0), (-.024, -.022, 0), (.024, -.022, 0), (.043, 0, 0), (.024, .022, 0), (-.024, .022, 0))]
        g.sweep(path, .0062, 3, m, closed=True)
    r, a, n = .135, 0.0, 14
    for k in range(n):      # one chain coiled inwards, links alternately flat and on edge so that they interlock
        link((r * math.cos(a), r * math.sin(a), .026 + .012 * k / n), a + math.pi / 2 + .03, math.radians(82) if k % 2 else 0)
        a += .06 / r
        r -= .0062
    K.write(o, g)
    return o


def foot_pump():
    o = item('Item_FootPump')
    g = K.Geo()
    paint, chrome = 'MAT_Item_Pump_Green', 'MAT_Tool_Chrome_Worn'
    steel, rubber, brass = 'MAT_Tool_Steel_Forged', 'MAT_Tool_Rubber_Grip', 'MAT_Item_Brass_Buckle'
    g.box((-.045, -.14, 0), (.045, .14, .009), steel)                       # base and feet
    g.box((-.07, -.14, 0), (.07, -.118, .012), steel)
    g.box((-.07, .118, 0), (.07, .14, .012), steel)
    g.cyl((0, -.085, .032), (0, .062, .042), .023, 10, paint)               # barrel
    g.cyl((0, -.098, .0311), (0, -.085, .032), .0255, 10, rubber)
    g.cyl((0, .062, .042), (0, .072, .0427), .0255, 10, steel)
    g.cyl((0, .07, .0425), (0, .108, .046), .0075, 6, chrome)               # piston rod
    for x in (-.033, .027):
        g.box((x, -.134, .009), (x + .006, -.11, .052), steel)              # hinge cheeks
    g.cyl((-.036, -.122, .046), (.036, -.122, .046), .005, 6, chrome)
    tilt = math.atan2(.04, .234)
    M = Matrix.Translation((0, -.122, .051)) @ Matrix.Rotation(tilt, 4, 'X')
    g.box((-.027, -.006, -.004), (.027, .234, .003), paint, M)              # pedal
    g.box((-.043, .19, -.004), (.043, .252, .004), paint, M)
    for k in range(3):
        g.box((-.04, .197 + k * .019, .004), (.04, .203 + k * .019, .0065), rubber, M)
    g.box((-.006, .098, .04), (.006, .112, .084), steel)                    # push link
    g.cyl((.02, -.045, .036), (.046, -.045, .036), .0215, 10, chrome)       # gauge
    g.cyl((.046, -.045, .036), (.0472, -.045, .036), .018, 10, 'MAT_Item_Plastic_White')
    g.box((.0472, -.046, .035), (.048, -.032, .037), steel)
    hose = [(-.014, -.072, .034), (-.04, -.092, .026), (-.056, -.075, .019), (-.061, -.03, .0185), (-.061, .045, .0185),
            (-.054, .09, .019), (-.036, .11, .02), (-.014, .116, .021)]
    g.sweep(hose, .0062, 4, rubber)
    g.cyl((-.016, .116, .021), (.012, .116, .021), .0075, 6, brass)
    K.write(o, g)
    return o


def run():
    K.mat('MAT_Item_Pump_Green', (.045, .10, .05), .35, .5)
    # redrawn items get a cube projection at these densities; the copied ones keep the UVs of their part
    texels = {'Item_FootPump': 4.0, 'Item_Spare_AirFilter': 1.0, 'Item_Spare_Piston': 3.0, 'Item_Spare_Chains': 6.0,
              **{'Item_Spare_Tire_' + k: 1.3 for k in ('Summer', 'Winter', 'Studded')}}
    new = [
        foot_pump(), air_filter(),
        copy_of('Item_Spare_OilFilter', 'Part_UMZ417_OilFilter_Cartridge', ratio=.8),
        copy_of('Item_Spare_FuelFilter', 'Part_UMZ417_FuelFilter',            # bowl, element, nipples; no hoses
                keep=lambda lo, hi, m: 'MAT_UMZ_Rubber_Hose' not in m),
        copy_of('Item_Spare_SparkPlug', 'Part_UMZ417_SparkPlug_1'),
        copy_of('Item_Spare_Rotor', 'Part_UMZ417_DistributorRotor'),
        copy_of('Item_Spare_VBelt', 'Part_UMZ417_V_Belt', ratio=.55),
        piston(),
        copy_of('Item_Spare_ConRod', 'Part_UMZ417_ConRod_1', ratio=.7),
        tyre('Item_Spare_Tire_Summer', 'summer'), tyre('Item_Spare_Tire_Winter', 'winter'),
        tyre('Item_Spare_Tire_Studded', 'studded'), chains(),
    ]
    for o in new:
        K.recentre(o)
        x, y = LAYOUT[o.name]
        o.location = (x, y, K.size(o).z / 2)
    bpy.context.view_layer.update()
    for o in new:
        if o.name in texels:
            K.box_uv(o, texels[o.name])
