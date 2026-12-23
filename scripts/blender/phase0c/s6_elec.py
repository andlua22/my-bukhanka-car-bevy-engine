"""Phase 0C step 6: the fastener library (0C.1), wire terminals (0C.8), and module 05 bolts, holes and colliders."""
import os

import bmesh
import bpy
from mathutils import Matrix, Vector

import uaz_tools as T
from phase0b.common import box_points, collider

LIBRARY = ('Bolt_M6_10mm', 'Bolt_M8_13mm', 'Bolt_M10_17mm', 'Bolt_M12_19mm', 'Lug_Nut_M14', 'U_Bolt_Axle', 'Hose_Clamp')
ELEC_PARTS = ('Part_Elec_Battery_12V', 'Part_Elec_FuseBox', 'Part_Elec_StarterRelay', 'Part_Elec_VoltageRegulator')
# Markers in 01-03 that doubled the 05 terminals; the game reads none of them by name.
OLD_CONNS = ('Conn_Alternator_BPlus', 'Conn_Carb_IdleValve', 'Conn_ClutchSlave_Hyd', 'Conn_Distributor_HV',
             'Conn_Distributor_LT', 'Conn_FuelSender_L', 'Conn_FuelSender_R', 'Conn_IgnitionCoil_BPlus',
             'Conn_IgnitionCoil_HV', 'Conn_RK_Speedo', 'Conn_Starter_BPlus')


# ---------------------------------------------------------------- shells
def shells(o):
    """Connected shells of a mesh object: dicts of verts (indices), mats, world bounds lo / hi and centre c."""
    me, M = o.data, T.world(o)
    up = list(range(len(me.vertices)))

    def find(i):
        while up[i] != i:
            up[i] = up[up[i]]
            i = up[i]
        return i
    for e in me.edges:
        up[find(e.vertices[0])] = find(e.vertices[1])
    g = {}
    for p in me.polygons:
        s = g.setdefault(find(p.vertices[0]), {'verts': set(), 'mats': set()})
        s['verts'].update(p.vertices)
        s['mats'].add(me.materials[p.material_index].name)
    for s in g.values():
        pts = [M @ me.vertices[i].co for i in s['verts']]
        s['lo'] = Vector([min(v[k] for v in pts) for k in range(3)])
        s['hi'] = Vector([max(v[k] for v in pts) for k in range(3)])
        s['c'], s['pts'] = (s['lo'] + s['hi']) / 2, pts
    return list(g.values())


def of_mat(o, mat):
    return [s for s in shells(o) if mat in s['mats']]


# ---------------------------------------------------------------- 0C.1 fastener library
def library():
    """Seven prototype objects at the origin, named after and linking the existing mesh data."""
    coll = bpy.data.collections['00_Fasteners_Library']
    for n in LIBRARY:
        me = bpy.data.meshes[n]
        o = bpy.data.objects.get(n) or bpy.data.objects.new(n, me)
        o.data = me
        if o.name not in coll.objects:
            coll.objects.link(o)
        o.parent, o.matrix_basis = None, Matrix()
        o.hide_render = o.hide_viewport = True


def export_fasteners(out_dir=None):
    """Write fasteners.glb: the seven prototypes, one node and one mesh each, named alike."""
    path = os.path.join(out_dir or os.path.join(T.ROOT, 'assets', 'models'), 'fasteners.glb')
    vl = bpy.context.view_layer
    objs = [bpy.data.objects[n] for n in LIBRARY]
    for o in bpy.context.selected_objects:
        o.select_set(False)
    state = {o: (o.hide_get(), o.hide_viewport) for o in objs}
    for o in objs:
        o.hide_viewport = False
        o.hide_set(False)
        o.select_set(True)
    vl.update()
    props = bpy.ops.export_scene.gltf.get_rna_type().properties
    kw = dict(filepath=path, export_format='GLB', use_selection=True, export_apply=True, export_yup=True,
              export_cameras=False, export_lights=False, export_animations=False, export_extras=False)
    bpy.ops.export_scene.gltf(**{k: v for k, v in kw.items() if k in props})
    for o, (h, hv) in state.items():
        o.select_set(False)
        o.hide_set(h)
        o.hide_viewport = hv
    return path


# ---------------------------------------------------------------- 0C.8 wiring
def terminals():
    """World point of the terminal each 05 `Conn_*` plugs on, read from the geometry: {conn name: (owner, point)}."""
    out = {}
    O = bpy.data.objects
    at = lambda n: T.world(O[n]).translation

    def near(conn, owner, mat):
        p = at(conn)
        s = min(of_mat(O[owner], mat), key=lambda s: (s['c'] - p).length)
        if (s['c'] - p).length > .05:
            raise ValueError(f'{conn}: no {mat} terminal of {owner} within 50 mm')
        return s

    def end(s, axis):
        """Centre of the face of the shell farthest along `axis`."""
        far = max(v.dot(axis) for v in s['pts'])
        face = [v for v in s['pts'] if v.dot(axis) > far - 4e-4]
        lo = Vector([min(v[k] for v in face) for k in range(3)])
        hi = Vector([max(v[k] for v in face) for k in range(3)])
        return (lo + hi) / 2
    up = Vector((0, 0, 1))

    def put(conn, owner, point):
        out[conn] = (owner, point)

    def top(conn, owner, mat):
        put(conn, owner, end(near(conn, owner, mat), up))

    def mid(conn, owner, mat):
        put(conn, owner, near(conn, owner, mat)['c'].copy())
    # studs that run through the middle of the plug
    mid('Conn_Alternator', 'Part_UMZ417_Alternator', 'MAT_UMZ_Brass_Copper')
    mid('Conn_Starter', 'Part_UMZ417_Starter', 'MAT_UMZ_Brass_Copper')
    # posts and towers the boot sits on: their end face
    for n in ('Pos', 'Neg'):
        top('Conn_Battery_' + n, 'Part_Elec_Battery_12V', 'MAT_Elec_Lead_Post')
    top('Conn_Coil_HV', 'Part_UMZ417_IgnitionCoil', 'MAT_UMZ_Bakelite_Brown')
    top('Conn_Coil_Low', 'Part_UMZ417_IgnitionCoil', 'MAT_UMZ_Brass_Copper')
    top('Conn_Dist_Center', 'Part_UMZ417_DistributorCap', 'MAT_UMZ_Bakelite_Brown')
    for i in range(1, 5):
        top(f'Conn_Dist_{i}', 'Part_UMZ417_DistributorCap', 'MAT_UMZ_Brass_Copper')
        c, owner = f'Conn_SparkPlug_{i}', f'Part_UMZ417_SparkPlug_{i}'
        axis = (T.world(O[c]).to_3x3() @ up).normalized()  # the boot is tilted along the plug
        put(c, owner, end(near(c, owner, 'MAT_UAZ_Steel_Zinc'), axis))
    for c in ('Conn_FuelSender_L_Plug', 'Conn_FuelSender_R_Plug'):
        x = at(c).x  # sides by the sign of X, never by the name
        owner = next(n for n in ('Part_Fuel_Tank_Left', 'Part_Fuel_Tank_Right')
                     if of_mat(O[n], 'MAT_UAZ_Steel_Zinc')[0]['c'].x * x > 0)
        top(c, owner, 'MAT_UAZ_Steel_Zinc')
    s = near('Conn_FuseBox', 'Part_Elec_FuseBox', 'MAT_Elec_Plug_Bakelite')
    put('Conn_FuseBox', 'Part_Elec_FuseBox', Vector((s['c'].x, s['hi'].y, s['c'].z)))  # the face towards the cab
    for c in ('Conn_Headlight_L', 'Conn_Headlight_R'):
        x = at(c).x
        owner = next(n for n in ('Part_UMZ417_HeadlightBulb_L', 'Part_UMZ417_HeadlightBulb_R')
                     if of_mat(O[n], 'MAT_UMZ_Brass_Copper')[0]['c'].x * x > 0)
        pins = [s for s in of_mat(O[owner], 'MAT_UMZ_Aluminum_Machined') if s['hi'].x - s['lo'].x < .006]
        tips = [end(s, Vector((0, 1, 0))) for s in pins]
        put(c, owner, sum(tips, Vector()) / len(tips))
    # tail lamps have no modelled terminal: the lead comes through the skin, so the plug sits on its inner face
    shell = O['Part_Body_MainShell']
    tree = T.bvh(shell)[0]
    for c in ('Conn_Taillight_L', 'Conn_Taillight_R'):
        p = at(c)
        d = (T.world(O[c]).to_3x3() @ Vector((0, 1, 0))).normalized()  # towards the lamp
        h, found = p - d * .06, []
        for _ in range(12):
            loc, nor, _, _ = tree.ray_cast(h, d, .12)
            if loc is None:
                break
            if nor.dot(d) < -.5:
                found.append(loc)
            h = loc + d * 1e-4
        put(c, shell.name, min(found, key=lambda v: (v - p).length))
    return out


def wiring():
    """Delete the doubled markers in 01-03 and put every 05 terminal on its stud, post or pin."""
    T.remove(OLD_CONNS)
    bpy.context.view_layer.update()
    moved = {}
    for n, (_, p) in terminals().items():
        o = bpy.data.objects[n]
        d = p - T.world(o).translation
        M = o.matrix_basis.copy()
        M.translation = p
        o.matrix_basis = M
        moved[n] = round(d.length * 1000, 2)
    bpy.context.view_layer.update()
    print('  conn moves (mm):', {n: v for n, v in moved.items() if v > .05})


# ---------------------------------------------------------------- module 05 geometry
def edit(o, fn):
    bm = bmesh.new()
    bm.from_mesh(o.data)
    bm.verts.ensure_lookup_table()
    fn(bm)
    bm.normal_update()
    bm.to_mesh(o.data)
    bm.free()


def add_ear(o, mat, root, tip, y_half, lo, hi, along):
    """Mounting tab with chamfered end, from x = `root` to x = `tip`.

    `along` = 'z': flat in the XY plane, thickness lo..hi in Z, centred on y = y_half[0];
    `along` = 'y': standing in the XZ plane, thickness lo..hi in Y, centred on z = y_half[0]."""
    c0, w = y_half
    ch = .006 if w > .011 else .004
    s = 1 if tip > root else -1
    outline = [(root, c0 - w), (tip - s * ch, c0 - w), (tip, c0 - w + ch), (tip, c0 + w - ch), (tip - s * ch, c0 + w), (root, c0 + w)]
    inv = T.world(o).inverted()
    mi = o.data.materials.find(mat)

    def fn(bm):
        uv = bm.loops.layers.uv.verify()
        pt = lambda u, v, t: inv @ Vector((u, v, t) if along == 'z' else (u, t, v))
        a = [bm.verts.new(pt(u, v, lo)) for u, v in outline]
        b = [bm.verts.new(pt(u, v, hi)) for u, v in outline]
        faces = [bm.faces.new((a[i], a[(i + 1) % 6], b[(i + 1) % 6], b[i])) for i in range(6)]
        for ring in (a, b):
            for q in ((0, 1, 2, 3), (0, 3, 4, 5)):
                faces.append(bm.faces.new([ring[i] for i in (q if ring is b else q[::-1])]))
        bmesh.ops.recalc_face_normals(bm, faces=faces)
        for f in faces:
            f.material_index = mi
            for l in f.loops:
                co = l.vert.co
                l[uv].uv = (co.x * 4, (co.y + co.z) * 4)
    edit(o, fn)


def move_socket(s, p):
    """Put a socket origin at the world point `p`, keeping its axis."""
    P = T.world(s.parent) @ s.matrix_parent_inverse
    M = s.matrix_basis.copy()
    M.translation = P.inverted() @ Vector(p)
    s.matrix_basis = M


def battery():
    """Floor bolts get ears outside the tray walls; the hold-down bar reaches past its studs."""
    o = bpy.data.objects['Part_Elec_Battery_12V']
    O = bpy.data.objects
    steel = of_mat(o, 'MAT_Elec_Steel_Bracket')
    tray = min(steel, key=lambda s: s['lo'].z)
    walls = sorted((s for s in steel if s['hi'].x - s['lo'].x < .012), key=lambda s: s['c'].x)
    bar = max(steel, key=lambda s: s['lo'].z)
    for side, wall, edge in ((-1, walls[0], walls[0]['lo'].x), (1, walls[-1], walls[-1]['hi'].x)):
        s = next(O[n] for n in ('Socket_Bolt_M8_BatFloor_L', 'Socket_Bolt_M8_BatFloor_R')
                 if (T.world(O[n]).translation.x - tray['c'].x) * side > 0)
        y = T.world(s).translation.y
        add_ear(o, 'MAT_Elec_Steel_Bracket', edge - side * .003, edge + side * .028, (y, .013), tray['lo'].z, tray['hi'].z, 'z')
        bpy.context.view_layer.update()
        move_socket(s, (edge + side * .014, y, tray['hi'].z))
    # hold-down bar: 12 mm of metal past each stud; studs end just under the hole in the bar
    inv = T.world(o).inverted()
    M = T.world(o)
    studs = of_mat(o, 'MAT_Elec_Brass')

    def fn(bm):
        for i in bar['verts']:
            p = M @ bm.verts[i].co
            p.y += .010 if p.y > bar['c'].y else -.010
            bm.verts[i].co = inv @ p
        for st in studs:
            for i in st['verts']:
                p = M @ bm.verts[i].co
                if p.z > st['c'].z:
                    p.z = bar['hi'].z - .0095
                    bm.verts[i].co = inv @ p
    edit(o, fn)


def regulator():
    """The two screws were buried in the regulator case: ears on the base plate carry them outside it."""
    o = bpy.data.objects['Part_Elec_VoltageRegulator']
    plate = of_mat(o, 'MAT_Elec_Steel_Bracket')[0]
    for n in ('Socket_Bolt_M6_VoltReg_L', 'Socket_Bolt_M6_VoltReg_R'):
        s = bpy.data.objects[n]
        p = T.world(s).translation
        side = 1 if p.x > plate['c'].x else -1
        edge = plate['hi'].x if side > 0 else plate['lo'].x
        add_ear(o, 'MAT_Elec_Steel_Bracket', edge - side * .003, edge + side * .019, (p.z, .010), plate['lo'].y, plate['hi'].y, 'y')
        bpy.context.view_layer.update()
        move_socket(s, (edge + side * .009, plate['hi'].y, p.z))


def bolts_and_holes():
    bpy.context.view_layer.update()
    socks = sorted((o for o in bpy.data.collections['05_Wiring_Electrical'].all_objects
                    if o.name.startswith('Socket_Bolt_')), key=lambda o: o.name)
    for s in socks:
        before = T.world(s).translation.copy()
        T.seat_bolt(s)
        bpy.context.view_layer.update()
        r = T.cut_hole(s) if T.needs_hole(s) else 'none'
        bpy.context.view_layer.update()
        print('  %s: seated by %.1f mm, hole %s' % (s.name, (T.world(s).translation - before).length * 1000, r))


def colliders():
    for n in ELEC_PARTS:
        o = bpy.data.objects[n]
        M = T.world(o)
        pts = [M @ v.co for v in o.data.vertices]
        lo = [min(p[k] for p in pts) for k in range(3)]
        hi = [max(p[k] for p in pts) for k in range(3)]
        collider('Col_' + n[len('Part_'):], n, box_points(lo, hi))


def run():
    library()
    bpy.context.view_layer.update()
    wiring()
    battery()
    bpy.context.view_layer.update()
    regulator()
    bpy.context.view_layer.update()
    bolts_and_holes()
    colliders()
    bpy.context.view_layer.update()
