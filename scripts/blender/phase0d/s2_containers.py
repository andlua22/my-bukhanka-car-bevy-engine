"""0D.3 / 0D.5: hollow toolbox and backpack, open necks on jerrycan and jugs, a pouring lip on the pan, fluid planes."""
import math

import bmesh
import bpy
from mathutils import Matrix, Vector as V

import kit as K
import uaz_tools as T

WALL = .003
CAPACITY = {'Tool_OilDrainPan': 9.0, 'Item_Canister_MotorOil_5L': 5.0, 'Item_Canister_Coolant_5L': 5.0}  # litres, as in inventory.rs
PAN_FLOOR = .012
JUG_FLOOR, JUG_CEIL = .004, .252


def obj(n):
    return bpy.data.objects[n]


def one(o, lo, hi):
    return K.find_shells(o, lo, hi)[0]


def toolbox():
    o = obj('Tool_Toolbox_Metal')
    drop = [one(o, (-.229, -.104, .0925), (.229, .104, .1245)),           # the slab that filled the box
            one(o, (-.064, -.1, .098), (-.056, .1, .14)), one(o, (.076, -.1, .098), (.084, .1, .14))]
    g, m = K.Geo(), 'MAT_Tool_Toolbox_Grey'
    for y in (-.05, 0, .05):                       # four long lanes on the floor
        g.box((-.228, y - .0012, .008), (.118, y + .0012, .022), m)
    g.box((.121, -.107, .092), (.232, .107, .096), m)     # small tray over the right end
    g.box((.121, -.107, .096), (.124, .107, .128), m)
    g.box((.124, -.0012, .096), (.232, .0012, .108), m)
    g.box((.1768, -.107, .096), (.1792, -.0012, .108), m)
    g.box((.1768, .0012, .096), (.1792, .107, .108), m)
    K.write(o, g, drop=drop)
    # The lid's top plate came from the 0C file with a zero-height edge band (12 zero-area faces).  It is convex, so
    # the hull of its own points is the same shape, closed and clean.
    lid = obj('Part_Toolbox_Lid')
    plate = K.find_shells(lid, (-.243, -.233, .054), (.243, .003, .062))
    idx = K.shell_verts(lid, plate)
    mat_name = lid.data.materials[next(p.material_index for p in lid.data.polygons if p.vertices[0] in set(idx))].name
    bm = bmesh.new()
    for p in {tuple(round(c, 5) for c in lid.data.vertices[i].co) for i in idx}:
        bm.verts.new(p)
    hull = bmesh.ops.convex_hull(bm, input=bm.verts[:])
    bmesh.ops.delete(bm, geom=list({e for e in hull['geom_interior'] if isinstance(e, bmesh.types.BMVert)}), context='VERTS')
    bm.verts.index_update()
    g = K.Geo()
    ids = g.pts([v.co.copy() for v in bm.verts])
    for face in bm.faces:
        g.face([ids[v.index] for v in face.verts], mat_name)
    bm.free()
    K.write(lid, g, drop=plate)


def backpack():
    o = obj('Item_Backpack_Canvas')
    loop = K.find_shells(o, (-.055, .057, .429), (.055, .079, .443))
    K.transform_shells(o, loop, Matrix.Translation((0, .012, -.011)))   # onto the back rim of the open mouth
    drop = [one(o, (-.17, -.09, 0), (.17, .09, .42)), one(o, (-.1437, -.0828, .399), (.1437, .0828, .431)),
            one(o, (-.173, -.093, 0), (.173, .093, .044))]
    g, canvas, leather = K.Geo(), 'MAT_Item_Canvas_Olive', 'MAT_Item_Leather_Strap'
    def r(cx, cy, z, hx, hy, rad):
        return K.rrect(cx, cy, z, hx, hy, rad, 2)
    out = [r(0, 0, .003, .164, .084, .02), r(0, 0, .014, .17, .09, .026), r(0, 0, .408, .17, .09, .026), r(0, 0, .42, .166, .086, .024)]
    inn = [r(0, 0, .42, .160, .080, .02), r(0, 0, .022, .160, .080, .02), r(0, 0, .014, .152, .072, .014)]
    ids = [g.pts(l) for l in out + inn]
    for a, b in zip(ids, ids[1:]):
        g.band(a, b, canvas)
    g.cap([ids[0]], canvas)
    g.cap([ids[-1]], canvas)
    # leather bottom: a shallow tray around the outside of the bag
    lo = [r(0, 0, 0, .173, .093, .027), r(0, 0, .044, .173, .093, .027), r(0, 0, .044, .1695, .0895, .026), r(0, 0, .0028, .1635, .0835, .02)]
    ids = [g.pts(l) for l in lo]
    for a, b in zip(ids, ids[1:]):
        g.band(a, b, leather)
    g.cap([ids[0]], leather)
    g.cap([ids[-1]], leather)
    K.write(o, g, drop=drop)


def neck_of(o, sid):
    """(centre, axis, half length) of a capped cylinder shell, axis pointing up."""
    idx = set(K.shell_verts(o, [sid]))
    P = [o.data.vertices[i].co for i in idx]

    def off_planes(n):      # how far the vertices are from lying on just the two end planes of axis n
        s = [p.dot(n) for p in P]
        return sum(min(v - min(s), max(s) - v) for v in s)
    d = min((p.normal for p in o.data.polygons if p.vertices[0] in idx), key=off_planes).copy()
    if d.z < 0:
        d.negate()
    c = sum(P, V()) / len(P)
    return c, d, max((p - c).dot(d) for p in P)


def jerrycan():
    o = obj('Item_Jerrycan_20L')
    neck = one(o, (-.0276, -.1801, .3942), (.0276, -.1072, .4684))
    nc, d, half = neck_of(o, neck)
    end = nc + d * half
    cap = [one(o, (-.0305, -.1914, .4381), (.0305, -.1281, .4827)), one(o, (-.008, -.1875, .4433), (.008, -.1425, .4687))]
    # the cap flips forward about a pin at the front of the neck
    pin = end + V((0, -d.z, -abs(d.y))).normalized() * .026
    K.transform_shells(o, cap, Matrix.Translation(pin) @ Matrix.Rotation(math.radians(150), 4, 'X') @ Matrix.Translation(-pin))
    drop = [neck, one(o, (-.0825, -.1725, 0), (.0825, .1725, .43)), one(o, (-.004, -.177, -.002), (.004, .177, .432))]
    g, m, steel = K.Geo(), 'MAT_Item_Jerrycan_Olive', 'MAT_Tool_Steel_Forged'
    hx, hy, H, b, r = .0825, .1725, .43, .012, K.rrect
    ro, ri = .022, .017
    ex = V((1, 0, 0))
    ey = d.cross(ex)

    def ring(rad, s=None, z=None):  # circle on the neck axis: at distance s from nc, or cut by the plane z
        out = []
        for k in range(12):
            a = 2 * math.pi * k / 12
            p = nc + (ex * math.cos(a) + ey * math.sin(a)) * rad
            out.append(p + d * (s if z is None else (z - p.z) / d.z))
        return out
    O = [g.pts(l) for l in (r(0, 0, 0, hx - b, hy - b, .01, 2), r(0, 0, b, hx, hy, .016, 2), r(0, 0, H - b, hx, hy, .016, 2),
                            r(0, 0, H, hx - .006, hy - .0035, .01, 2))]
    I = [g.pts(l) for l in (r(0, 0, H - WALL, hx - WALL, hy - WALL, .012, 2), r(0, 0, b, hx - WALL, hy - WALL, .012, 2),
                            r(0, 0, WALL, hx - b, hy - b, .008, 2))]
    hole_o, top_o, top_i, hole_i = (g.pts(l) for l in (ring(ro, z=H), ring(ro, s=half), ring(ri, s=half), ring(ri, z=H - WALL)))
    g.cap([O[0]], m)
    for a, c in zip(O, O[1:]):
        g.band(a, c, m)
    g.cap([O[-1], hole_o], m)
    g.band(hole_o, top_o, m)
    g.band(top_o, top_i, steel)
    g.band(top_i, hole_i, steel)
    g.cap([I[0], hole_i], m)
    for a, c in zip(I, I[1:]):
        g.band(a, c, m)
    g.cap([I[-1]], m)
    # welded seam along the body outline (it used to be a slab through the middle), open at the neck
    g.sweep([(0, y, z) for y, z in ((-.1715, .398), (-.1715, .012), (-.161, .0022), (.161, .0022), (.1715, .012), (.1715, .418),
                                    (.1655, .4305), (-.105, .4305))], .0042, 4, steel)
    g.box((-.006, -.184, .433), (.006, -.171, .447), steel)     # hinge of the flipped cap
    K.write(o, g, drop=drop)
    o['spout'] = list(end)
    o['spout_axis'] = list(d)


def jug(name, body, shoulder, neck, cap, post):
    o = obj(name)
    drop = [one(o, *body), one(o, *shoulder), one(o, *neck)]
    idx = set(K.shell_verts(o, [drop[0]]))
    plastic = o.data.materials[next(p.material_index for p in o.data.polygons if p.vertices[0] in idx)].name
    cap_id = one(o, *cap)
    yn, ztop = (neck[0][1] + neck[1][1]) / 2, neck[1][2]
    zs = shoulder[1][2]
    cap_mid = (V(cap[0]) + V(cap[1])) / 2
    cap_half = (cap[1][2] - cap[0][2]) / 2
    K.transform_shells(o, [cap_id], Matrix.Translation(V((0, yn + .056, zs + cap_half + .0002)) - cap_mid))  # off, on the shoulder
    # the hidden post of the handle would stand in the cavity: squeeze it up to the top of the body
    for i in K.shell_verts(o, [one(o, *post)]):
        v = o.data.vertices[i]
        v.co.z = .2535 + (v.co.z - post[0][2]) / (post[1][2] - post[0][2]) * (post[1][2] - .2535)
    hx, hy, H = body[1][0], body[1][1], body[1][2]
    z0, r, b = body[0][2], K.rrect, .01
    g = K.Geo()
    ix, iy = hx - WALL, hy - WALL
    O = [g.pts(l) for l in (r(0, 0, z0, hx - b, hy - b, .012, 2), r(0, 0, z0 + b, hx, hy, .018, 2), r(0, 0, H - b, hx, hy, .018, 2),
                            r(0, 0, H, hx - b, hy - b, .012, 2))]
    front, back = yn - .0245, .011          # shoulder block: from just ahead of the neck to the handle
    yc, half = (front + back) / 2, (back - front) / 2
    S = [g.pts(l) for l in (r(0, yc, H, .050, half, .006, 2), r(0, yc, zs, .046, half - .0003, .006, 2))]
    ro, ri = .0222, .0172
    ring = lambda rad, z: K.circle((0, yn, z), (0, 0, 1), rad, 12)
    base, top_o, top_i, bore = (g.pts(l) for l in (ring(ro, zs), ring(ro, ztop), ring(ri, ztop), ring(ri, JUG_CEIL)))
    I = [g.pts(l) for l in (r(0, 0, JUG_CEIL, ix, iy, .014, 2), r(0, 0, JUG_FLOOR, ix, iy, .014, 2))]
    g.cap([O[0]], plastic)
    for a, c in zip(O, O[1:]):
        g.band(a, c, plastic)
    g.cap([O[-1], S[0]], plastic)
    for a, c in zip(S, S[1:]):
        g.band(a, c, plastic)
    g.cap([S[-1], base], plastic)
    g.band(base, top_o, plastic)
    g.band(top_o, top_i, plastic)
    g.band(top_i, bore, plastic)
    g.cap([I[0], bore], plastic)
    g.band(I[0], I[1], plastic)
    g.cap([I[1]], plastic)
    K.write(o, g, drop=drop)
    o['spout'] = [0.0, yn, ztop]
    o['spout_axis'] = [0.0, 0.0, 1.0]


def prism_x(g, x0, x1, yz, m):
    g.loft([[(x0, y, z) for y, z in yz], [(x1, y, z) for y, z in yz]], m)


def pan():
    o = obj('Tool_OilDrainPan')
    drop = [one(o, (.198, -.18, 0), (.21, .18, .105)), one(o, (.207, -.195, .092), (.229, .195, .106)),
            one(o, (.2115, -.1576, .0826), (.2605, -.1016, .1074))]
    g, m = K.Geo(), 'MAT_Tool_OilPan_Black'
    a, b = -.153, -.106        # notch in the +X wall
    prism_x(g, .198, .21, [(-.18, 0), (.18, 0), (.18, .105), (b, .105), (b, .086), (a, .086), (a, .105), (-.18, .105)], m)
    g.box((.207, -.195, .092), (.229, a - .004, .106), m)
    g.box((.207, b + .004, .092), (.229, .195, .106), m)
    prism_x(g, .2095, .262, [(a - .004, .082), (b + .004, .082), (b + .004, .1074), (b, .1074), (b, .086), (a, .086),
                             (a, .1074), (a - .004, .1074)], m)
    K.write(o, g, drop=drop)
    o['spout'] = [.262, (a + b) / 2, .086]
    o['spout_axis'] = [1.0, 0.0, 0.0]


def fluid(container, floor, loop_xy, material):
    """Part_FluidLevel_<container>: origin on the inner floor, surface at local z = full (so scale.z = fill)."""
    area = sum(a[0] * b[1] - b[0] * a[1] for a, b in zip(loop_xy, loop_xy[1:] + loop_xy[:1])) / 2
    full = CAPACITY[container] / 1000 / area
    name = 'Part_FluidLevel_' + container
    c = obj(container)
    o = K.new_mesh(name, K.C06, T.world(c) @ V((0, 0, floor)), parent=container)
    g = K.Geo()
    g.cap([g.pts([(x, y, full) for x, y in loop_xy])], material)
    g.flat = set(range(len(g.f)))
    for k, f in enumerate(g.f):
        p = [g.v[i] for i in f]
        if (p[1] - p[0]).cross(p[2] - p[0]).z < 0:
            g.f[k] = f[::-1]
    K.write(o, g)
    o['capacity_l'] = CAPACITY[container]
    return o


def fluids():
    K.mat('MAT_Fluid_MotorOil', (.10, .048, .006), 0.0, .08)
    K.mat('MAT_Fluid_Coolant', (.015, .20, .17), 0.0, .08)
    new = [fluid('Tool_OilDrainPan', PAN_FLOOR, [(-.1975, -.1675), (.1975, -.1675), (.1975, .1675), (-.1975, .1675)], 'MAT_Fluid_MotorOil')]
    for name, hy, m in (('Item_Canister_MotorOil_5L', .105, 'MAT_Fluid_MotorOil'), ('Item_Canister_Coolant_5L', .1025, 'MAT_Fluid_Coolant')):
        loop = [(p.x, p.y) for p in K.rrect(0, 0, 0, .0625 - WALL - .0002, hy - WALL - .0002, .0138, 2)]
        new.append(fluid(name, JUG_FLOOR, loop, m))
    return new


def run():
    names = ('Tool_Toolbox_Metal', 'Part_Toolbox_Lid', 'Item_Backpack_Canvas', 'Item_Jerrycan_20L', 'Item_Canister_MotorOil_5L',
             'Item_Canister_Coolant_5L', 'Tool_OilDrainPan')
    texels = {n: K.density(obj(n)) for n in names}
    toolbox()
    backpack()
    jerrycan()
    jug('Item_Canister_MotorOil_5L', ((-.0625, -.105, .001), (.0625, .105, .259)), ((-.055, -.1042, .2286), (.055, .0142, .3014)),
        ((-.024, -.092, .279), (.024, -.044, .311)), ((-.0276, -.096, .3), (.0276, -.04, .324)),
        ((-.02, .07, .174), (.02, .106, .266)))
    jug('Item_Canister_Coolant_5L', ((-.0625, -.1025, .001), (.0625, .1025, .255)), ((-.054, -.0995, .2273), (.054, .0155, .2967)),
        ((-.023, -.089, .277), (.023, -.043, .307)), ((-.0266, -.093, .296), (.0266, -.039, .32)),
        ((-.019, .069, .173), (.019, .103, .263)))
    pan()
    new = fluids()
    for n in names:
        K.box_uv(obj(n), texels[n])
    for o in new:
        K.box_uv(o, 3.0)
