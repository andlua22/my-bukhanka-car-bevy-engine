"""0A.3 / 0A.4: windscreen, wipers, visors, mirror, dash top and grille."""
import re

import bpy
from uaz_contours import *
from uaz_tools import bvh, new_part, overlaps, remove, world

BLK, CHR, GLS, GREY, HNG = 'MAT_Body_BlackTrim', 'MAT_Body_Chrome', 'MAT_Body_Glass', 'MAT_Body_DashGrey', 'MAT_Body_HingeDark'
SEAL_K = 1.09        # skin length per metre of nominal z on the raked screen
GLASS_W = -.007      # glass sits this far under the skin
PIVOT = (.480, 1.360)  # wiper spindle, |x| and nominal z on the cowl
SWEEP = .95          # rad, cab_controls.rs


# ------------------------------------------------------------------ helpers
def loft(m, rings, mat, closed=False, caps=True):
    """Join equal rings of points into one closed solid, faces outward."""
    ix = [[m.vert(p) for p in r] for r in rings]
    k, n, st = len(rings[0]), len(rings), len(m.f)
    for i in range(n if closed else n - 1):
        a, b = ix[i], ix[(i + 1) % n]
        for j in range(k):
            m.face([a[j], a[(j + 1) % k], b[(j + 1) % k], b[j]], mat)
    if not closed and caps:
        m.fan(ix[0][::-1], mat)
        m.fan(ix[-1], mat)
    c = m.v[ix[0][0]]
    if sum((m.v[f[0]] - c).dot((m.v[f[a]] - c).cross(m.v[f[a + 1]] - c)) for f in m.f[st:] for a in range(1, len(f) - 1)) < 0:
        for i in range(st, len(m.f)):
            m.f[i], m.uv[i] = m.f[i][::-1], m.uv[i][::-1]


def ribbon(m, loop, prof, mat, k=1.0):
    """Closed trim ring on the body: every profile point (u inwards, w out) is laid on the skin itself."""
    flat = [Vector((p.x, p.y * k)) for p in loop]
    offs = {u: inset(flat, u) for u in {u for u, _ in prof}}
    loft(m, [[S(offs[u][i].x, offs[u][i].y / k) + N(offs[u][i].x, offs[u][i].y / k) * w for u, w in prof]
             for i in range(len(loop))], mat, closed=True)


def corner_loop(poly, rs, segs, splits, ease=0.0):
    """rounded() with its own segment count per corner and `splits` spans per straight edge.

    ease > 0 draws the spans together towards the corners, where the nose curves back."""
    at = lambda t: t * (1 - ease) + (.5 - .5 * math.cos(math.pi * t)) * ease
    pts = []
    for i in range(len(poly)):
        r = rounded(poly, [rs[j] if j == i else 0 for j in range(len(poly))], segs[i])
        # the arc is the run of points that are not other corners
        pts.append([p for p in r if all((p - Vector(q)).length > 1e-6 for j, q in enumerate(poly) if j != i)])
    out = []
    for i, arc in enumerate(pts):
        a, b = arc[-1], pts[(i + 1) % len(pts)][0]
        out += arc + [a.lerp(b, at(j / splits[i])) for j in range(1, splits[i])]
    return out


def skin_bvh(s1=1.60, z0=1.0, z1=1.86):
    """Fine sheet of the outer skin around the nose, for nearest-point queries."""
    from mathutils.bvhtree import BVHTree
    ns, nz = 160, 86
    V = [S(-s1 + 2 * s1 * i / ns, z0 + (z1 - z0) * j / nz) for i in range(ns + 1) for j in range(nz + 1)]
    F_ = [(i * (nz + 1) + j, (i + 1) * (nz + 1) + j, (i + 1) * (nz + 1) + j + 1, i * (nz + 1) + j + 1) for i in range(ns) for j in range(nz)]
    return BVHTree.FromPolygons(V, F_)


def hull_col(name, pts, extra=(), pad=.001):
    """Rebuild Col_<name> as the convex body cut out by the support planes of `pts` (few faces, identity local)."""
    o, par = bpy.data.objects[name], bpy.data.objects[name].parent
    inv = world(par).inverted()
    lo = [min(p[k] for p in pts) - .1 for k in range(3)]
    hi = [max(p[k] for p in pts) + .1 for k in range(3)]
    bm = bmesh.new()
    bmesh.ops.create_cube(bm, size=1)
    for v in bm.verts:
        v.co = Vector([hi[k] if v.co[k] > 0 else lo[k] for k in range(3)])
    ax = [Vector(a) * s for a in ((1, 0, 0), (0, 1, 0), (0, 0, 1)) for s in (1, -1)] + [Vector(e).normalized() for e in extra]
    for n in ax:
        d = max(p.dot(n) for p in pts) + pad
        g = bmesh.ops.bisect_plane(bm, geom=[*bm.verts, *bm.edges, *bm.faces], plane_co=n * d, plane_no=n, clear_outer=True, dist=1e-6)
        ed = [e for e in g['geom_cut'] if isinstance(e, bmesh.types.BMEdge)]
        if ed:
            bmesh.ops.contextual_create(bm, geom=ed)
    bmesh.ops.remove_doubles(bm, verts=bm.verts, dist=5e-4)
    bmesh.ops.dissolve_degenerate(bm, edges=bm.edges, dist=1e-5)
    bmesh.ops.triangulate(bm, faces=[f for f in bm.faces if len(f.verts) > 4])
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    bm.transform(inv)
    me = bpy.data.meshes.new(name)
    bm.to_mesh(me)
    bm.free()
    old, o.data = o.data, me
    if old.users == 0:
        bpy.data.meshes.remove(old)
    me.name = name
    o.matrix_parent_inverse, o.matrix_basis = Matrix(), Matrix()


def place(o, M):
    """Set the world matrix of a child whatever its parent's state."""
    o.matrix_parent_inverse = Matrix()
    o.matrix_basis = world(o.parent).inverted() @ M


def frame(p, n):
    return Matrix.Translation(p) @ n.to_track_quat('Z', 'Y').to_matrix().to_4x4()


def pts_of(o):
    M = world(o)
    return [M @ v.co for v in o.data.vertices]


# ------------------------------------------------------------------ windscreen
def windscreen():
    remove(['Part_Body_Windshield_L', 'Part_Body_Windshield_R'])
    m = Mesh()
    loop = front_loop(corner_loop(SCREEN, [.070] * 4, [4] * 4, [8, 2, 8, 2], ease=.5))
    # a bead lying on the skin, the reveal down to the glass, and a leg that grips the cut edge
    # of the shell (its back face runs into the sheet metal, so no gap shows from the cab)
    ribbon(m, loop, [(-.012, .0012), (-.0045, .0085), (.0070, .0075), (.0120, -.0265), (-.0050, -.0245), (.0020, .0012)],
           BLK, SEAL_K)
    g = [Vector((p.x, p.y / SEAL_K)) for p in inset([Vector((p.x, p.y * SEAL_K)) for p in loop], .0045)]
    pts = [(math.copysign(s_of_x(x, z), x), z) for z, h, zs in ((1.47, .700, 8), (1.70, .665, 7))
           for x in [h * (2 * i / zs - 1) for i in range(zs + 1)]]
    m.panel(g, (), pts, thick=0, lift=GLASS_W, mat=GLS, clear=.01)
    o = new_part('Part_Body_Windshield', loc=S(0, 1.60) + N(0, 1.60) * GLASS_W)
    m.write(o, sharp_deg=70)
    return o


def glass_tree(o):
    """BVH of the glass sheet alone (world)."""
    from mathutils.bvhtree import BVHTree
    M = world(o)
    gi = [m.name for m in o.data.materials].index(GLS)
    return BVHTree.FromPolygons([M @ v.co for v in o.data.vertices], [p.vertices[:] for p in o.data.polygons if p.material_index == gi])


# ------------------------------------------------------------------ wipers
def wiper(name, sg, gt):
    """Arm and blade parked along the lower seal, as in references/uaz452_interior/09."""
    m = Mesh()
    at = lambda x, z, w=0.0: S(sg * s_of_x(x, z), z) + N(sg * s_of_x(x, z), z) * w
    px, pz = PIVOT
    P = at(px, pz)
    ax = (N(sg * s_of_x(px, 1.392), 1.392) + N(sg * s_of_x(px, pz), pz)).normalized()
    up = Vector((0, 0, 1))
    # blade: 5 stations, wiping edge 3 mm off the glass
    st = [(.400 - .0885 * i, 1.4185) for i in range(5)]
    base = []
    for x, z in st:
        q, n, _, _ = gt.find_nearest(at(x, z, GLASS_W))
        base.append((q, n if n.y < 0 else -n))
    T = (base[-1][0] - base[0][0]).normalized()
    rings = []
    for i, (q, n) in enumerate(base):
        b = n.cross(T).normalized()
        h = .0125 if 0 < i < 4 else .0085
        rings.append([q + n * .003 - b * .0014, q + n * .003 + b * .0014, q + n * (.003 + h) + b * .0042, q + n * (.003 + h) - b * .0042])
    loft(m, rings, BLK)
    # arm: spindle head to the middle of the blade
    q, n = base[2]
    end = q + n * .0195
    a0 = P + ax * .0150
    d = (end - a0)
    arm = []
    for t, h, wd, th in ((-.045, 0, .0092, .0032), (.42, .0040, .0068, .0028), (1.0, 0, .0038, .0022)):
        c = a0 + d * t
        nn = ax.lerp(n, max(0, t)).normalized()
        b = nn.cross(d).normalized()
        c = c + nn * h
        arm.append([c - b * wd - nn * th, c + b * wd - nn * th, c + b * wd * .75 + nn * th, c - b * wd * .75 + nn * th])
    loft(m, arm, CHR)
    # clip between arm and blade
    M = Matrix.Translation(q) @ Matrix((T, n.cross(T).normalized(), n)).transposed().to_4x4()
    m.box((-.013, -.0052, .0125), (.013, .0052, .0200), BLK, M)
    # spindle: rubber foot seated in the cowl, chrome cap
    F_ = frame(P, ax)
    m.revolve([(0, -.0060), (.0145, -.0060), (.0130, .0090), (0, .0090)], BLK, F_, 6)
    m.revolve([(0, .0085), (.0100, .0085), (.0088, .0215), (0, .0235)], CHR, F_, 6)
    o = new_part(name, loc=P)
    m.write(o, sharp_deg=40)
    return o


def sweep_report(o, sg, gt, axis, label):
    """Smallest and largest glass clearance of the wiping edge over the stroke, inward-parked blade swinging up."""
    p0 = world(o).translation
    me, M = o.data, world(o)
    dark = {i for i, x in enumerate(me.materials) if x.name == BLK}
    V = [M @ me.vertices[i].co for i in {i for p in me.polygons if p.material_index in dark for i in p.vertices}]
    V = [v for v in V if (v - p0).length > .06]
    lo, hi = (9, 0), -9
    for k in range(20):
        th = SWEEP * k / 19
        R3 = Matrix.Rotation(-sg * th, 3, axis)
        d = []
        for v in V:
            p = p0 + R3 @ (v - p0)
            h = gt.ray_cast(p + axis * .2, -axis)
            if h[0]:
                d.append((p - h[0]).dot(axis))
        lo = min(lo, (min(d), round(th, 2)))
        hi = max(hi, min(d))
    print(f'  {o.name} {label}: wiping-edge gap over 0..{SWEEP} rad: min {lo[0] * 1000:.1f} mm at {lo[1]} rad, largest {hi * 1000:.1f} mm')
    return lo[0]


def wipers(ws):
    gt = glass_tree(ws)
    bv = lambda v: tuple(round(c, 3) for c in (v.x, v.z, -v.y))
    for name, sg in (('Part_Body_Wiper_L', 1), ('Part_Body_Wiper_R', -1)):
        o = wiper(name, sg, gt)
        q, n, _, _ = gt.find_nearest(world(o).translation)
        n = N(sg * s_of_x(PIVOT[0], 1.404), 1.404)
        print(f'  {name} pivot {tuple(round(c, 4) for c in world(o).translation)} glass normal Blender {tuple(round(c, 3) for c in n)} Bevy {bv(n)}')
        sweep_report(o, sg, gt, n, 'about the glass normal')
        sweep_report(o, sg, gt, Vector((sg * .275, -.923, .269)).normalized(), 'about the axis of body_layout.rs')
        # best single axis: coarse to fine around the glass normal; the blade should stay 3 mm off the glass
        a, d = n, .06
        cost = lambda v: (lambda g: max(max(g) - .003, .003 - min(g)) + 10 * max(0, .0015 - min(g)))(gaps(o, sg, gt, v))
        while d > .0008:
            c = [(a + Vector((i * d, 0, j * d))).normalized() for i in range(-4, 5) for j in range(-4, 5)]
            a, d = min(c, key=cost), d / 3
        print(f'  {name} best axis Blender {tuple(round(c, 3) for c in a)} Bevy {bv(a)}')
        sweep_report(o, sg, gt, a, 'about the best axis')


def gaps(o, sg, gt, axis, n=8):
    p0, M, me = world(o).translation, world(o), o.data
    bl = me.materials.find(BLK)
    V = [M @ me.vertices[i].co for i in {i for p in me.polygons if p.material_index == bl for i in p.vertices}]
    V = [v for v in V if (v - p0).length > .06]
    out = []
    for k in range(n):
        R3 = Matrix.Rotation(-sg * SWEEP * k / (n - 1), 3, axis)
        d = []
        for v in V:
            p = p0 + R3 @ (v - p0)
            h = gt.ray_cast(p + axis * .2, -axis)
            if h[0]:
                d.append((p - h[0]).dot(axis))
        out.append(min(d))
    return out


# ------------------------------------------------------------------ header fittings
def fittings():
    O = bpy.data.objects
    sh, _ = bvh(O['Part_Body_MainShell'])
    up = Vector((0, 0, 1))
    # visors: folded up against the roof just behind the header. *_L is the -X one.
    o = O['Part_Body_SunVisor_L']
    sg = 1 if world(o).translation.x > 0 else -1
    hit = lambda x, y: sh.ray_cast(Vector((x, y, 1.70)), up)[0]
    c = Vector((sg * .41, -1.460, 0))
    X = (hit(c.x + .19, c.y) - hit(c.x - .19, c.y)).normalized()
    Z = hit(c.x, c.y + .045) - hit(c.x, c.y - .045)
    Z = (Z - X * Z.dot(X)).normalized()
    c.z = hit(c.x, c.y).z - .04
    o.matrix_world = Matrix.Translation(c) @ Matrix((X, Z.cross(X), Z)).transposed().to_4x4()
    dz = min(h[0].z - q.z for q in pts_of(o) if (h := sh.ray_cast(Vector((q.x, q.y, 1.70)), up))[0])
    o.matrix_world = Matrix.Translation(up * (dz - .0015)) @ o.matrix_world
    # the other visor was a shifted copy with its hinge rod inboard: make it the mirror image
    r, m = O['Part_Body_SunVisor_R'], Mesh()
    ix = [m.vert((-q.x, q.y, q.z)) for q in pts_of(o)]
    for f in o.data.polygons:
        m.face([ix[i] for i in reversed(f.vertices)], o.data.materials[f.material_index].name)
    F_ = Matrix.Diagonal((-1, 1, 1, 1))
    r.matrix_world = F_ @ world(o) @ F_
    m.write(r)
    # mirror: foot under the roof skin on the centre line
    o = O['Part_Body_RearViewMirror']
    v = pts_of(o)
    foot = [q for q in v if q.z > max(p.z for p in v) - .003]
    cy = sum(q.y for q in foot) / len(foot)
    y = S(0, 1.80).y + .110
    hit = min(sh.ray_cast(Vector((q.x, q.y - cy + y, 1.75)), up)[0].z for q in foot)
    o.matrix_world = Matrix.Translation((0, y - cy, hit - .0005 - max(p.z for p in v))) @ world(o)


# ------------------------------------------------------------------ dashboard
DASH_Y = -1.858      # nothing of the dash is ahead of this
# hood over the gauges: it droops and thins out where the cowl closes in on the outer gauge
#         x:     inboard end                                       outboard end
HOOD_X = (.350, .356, .560, .640, .690, .730, .760, .780, .786)
HOOD_TOP = Pchip([(.35, 1.365), (.64, 1.365), (.70, 1.360), (.75, 1.347), (.786, 1.332)])
HOOD_BOT = Pchip([(.35, 1.331), (.64, 1.331), (.70, 1.329), (.75, 1.322), (.786, 1.315)])


def shells_of(bm):
    seen, out = set(), []
    for f0 in bm.faces:
        if f0 in seen:
            continue
        st, sh = [f0], []
        seen.add(f0)
        while st:
            f = st.pop()
            sh.append(f)
            for e in f.edges:
                for g in e.link_faces:
                    if g not in seen:
                        seen.add(g)
                        st.append(g)
        out.append(sh)
    return out


def gauge(m, c, r_out, r_in, seg, move=lambda p: p):
    """Bezel and dial as one closed solid: side wall, dished chrome ring, dial at y -1.753 under the needle."""
    M = Matrix.Translation((c[0], 0, c[1])) @ Matrix(((1, 0, 0), (0, 0, 1), (0, -1, 0))).to_4x4()   # local +Z = Blender +Y
    at = lambda r, y, k: M @ Vector((r * math.cos(2 * math.pi * k / seg), r * math.sin(2 * math.pi * k / seg), y))
    rings = [[m.vert(move(at(r, y, k)) if r == r_out else at(r, y, k)) for k in range(seg)]   # the dial itself stays flat
             for r, y in ((r_out, -1.766), (r_out, -1.7455), (r_in, -1.753))]
    for a, b in zip(rings, rings[1:]):
        for k in range(seg):
            j = (k + 1) % seg
            m.face([a[k], a[j], b[j], b[k]], CHR)
    m.fan(rings[0][::-1], CHR)
    m.fan(rings[2], 'MAT_Body_Dial_Dark')


def dashboard():
    O = bpy.data.objects
    o = O['Part_Body_Dashboard']
    M = world(o)
    sk = skin_bvh()

    edge = Pchip([(1.0, -1.745), (1.120, -1.722), (1.308, -1.671), (1.590, -1.545)])   # front edge of the cab doors

    def push(p, clr=.0285, back=None):
        p = Vector(p)
        for _ in range(4):
            q, n, _, _ = sk.find_nearest(p)
            # the door opening carries a return flange 66 mm deep: stay clear of it
            c = max(clr, .0285 + .0445 * smooth(-.085, -.035, q.y - edge(q.z)))
            if (p - q).dot(n) > -c:
                p = q - n * c
        if back is not None and p.y > back:   # keep the gauge face where it is: slide down under the cowl instead
            p.y = back
            for _ in range(60):
                q, n, _, _ = sk.find_nearest(p)
                if (p - q).dot(n) <= -clr:
                    break
                p.z -= .001
        p.y = max(p.y, DASH_Y)
        return p

    def front(x, y, z, clr=.0290):
        """First y behind `y` where a point has `clr` to the outer skin (sheet 22 mm + air)."""
        while y < -1.60:
            p = Vector((x, y, z))
            q, n, _, _ = sk.find_nearest(p)
            if (p - q).dot(n) <= -clr:
                break
            y += .001
        return y
    bm = bmesh.new()
    bm.from_mesh(o.data)
    bm.transform(M)
    names = [x.name for x in o.data.materials]
    gone, big, dials, ticks = [], [], [], []
    for sh in shells_of(bm):
        vs = {v for f in sh for v in f.verts}
        b = [(min(v.co[k] for v in vs), max(v.co[k] for v in vs)) for k in range(3)]
        mat, wide = names[sh[0].material_index], b[0][1] - b[0][0]
        c = [(q[0] + q[1]) / 2 for q in b]
        if wide > .4 and b[2][1] > 1.34:      # panel, crash pad, gauge hood: lofted again below
            gone += sh
            big.append((b, mat))
        elif mat == CHR and wide > .05:       # gauge bezels, with the dial behind each: one solid below
            gone += sh
            dials.append((c[0], c[2], wide / 2))
        elif mat == 'MAT_Body_Dial_Dark':
            gone += sh
        elif mat == 'MAT_Body_GaugeFace':     # scale marks: hexagonal bars, plain ones below
            gone += sh
            ticks.append([v.co.copy() for v in vs])
        elif b[2][0] > 1.375:                 # four defroster slots: slide to where the pad still has depth
            nx = math.copysign(.115 if abs(c[0]) < .5 else .245, c[0])
            for v in vs:
                v.co += Vector((nx - c[0], -1.8015 - c[1], 0))
        elif c[0] > .8 and b[2][1] > 1.33:    # outer cheek of the gauges: only its lower part clears the door post
            for v in vs:
                v.co.z = b[2][0] + (v.co.z - b[2][0]) * ((1.262 - b[2][0]) / (b[2][1] - b[2][0]))
                v.co = push(v.co - Vector((.006, 0, 0)))
        elif b[1][0] < DASH_Y or b[2][1] > 1.33:
            for v in vs:
                v.co = push(v.co)
    if big:
        bmesh.ops.delete(bm, geom=gone, context='FACES')
    bmesh.ops.triangulate(bm, faces=[f for f in bm.faces if len(f.verts) > 4])
    bmesh.ops.remove_doubles(bm, verts=bm.verts, dist=2e-5)
    bmesh.ops.dissolve_degenerate(bm, edges=bm.edges, dist=1e-5)
    m = Mesh()
    bm.verts.index_update()
    ix = [m.vert(v.co) for v in bm.verts]
    for f in bm.faces:
        m.face([ix[v.index] for v in f.verts], names[f.material_index])
    bm.free()
    for x, z, r in dials:
        gauge(m, (x, z), r, r * .0515 / .0627, 32 if r > .05 else 24,
              (lambda p: push(p, .0310)) if x + r > .8 else (lambda p: p))   # the outer rim grazes the cowl by a few mm
    for t in ticks:
        c = sum(t, Vector()) / len(t)
        x, z, _ = min(dials, key=lambda d: (Vector(d[:2]) - Vector((c.x, c.z))).length - d[2])
        e = Vector((c.x - x, 0, c.z - z)).normalized()
        h = max(abs((p - c).dot(e)) for p in t)
        m.box((-h, -.0016, -.0022), (h, .0016, .0015), 'MAT_Body_GaugeFace',
              Matrix.Translation(c) @ Matrix((e, Vector((0, 1, 0)).cross(e), Vector((0, 1, 0)))).transposed().to_4x4())
    for b, mat in big:
        (x0, x1), (y0, y1), (z0, z1) = b
        r = min(.018, (z1 - z0) * .45)
        # only the edges on the cab side are rounded, the front ones are out of sight under the cowl
        sec = lambda ya, yb, za, zb, tops: (lambda q: q[:7] + [q[6].lerp(q[7], t) for t in tops] + q[7:])(
            rounded([(ya, za), (yb, za), (yb, zb), (ya, zb)], [0, min(r, (yb - ya) * .45, (zb - za) * .45)] * 1 + [min(r, (yb - ya) * .45, (zb - za) * .45), 0], 2))
        rings = []
        if x0 > 0:                            # gauge hood
            for x in HOOD_X:
                za, zb, k = HOOD_BOT(x), HOOD_TOP(x), .84 if x in (HOOD_X[0], HOOD_X[-1]) else 1
                ya = front(x, y0, zb)
                q = sec(min(ya, y1 - .016), y1, za, zb, ())
                c = Vector(((ya + y1) / 2, (za + zb) / 2))
                rings.append([Vector((x, c.x + (p.x - c.x) * k, c.y + (p.y - c.y) * k)) for p in q])
        else:
            pad = y0 < -1.92                  # crash pad: it runs out where the glass meets the dash
            xs = (.649, .600, .520, .400, .220) if pad else (.854, .800, .740, .680, .600, .450)
            x1 = .655 if pad else x1
            xs = [x1, *xs]
            xs = [-x for x in xs] + [0] + xs[::-1]
            q = sec(y0, y1, z0, z1, (.36, .68) if pad else (.5,))
            cy, cz = (y0 + y1) / 2, (z0 + z1) / 2
            for x in xs:
                k = .90 if abs(x) == x1 else 1
                rings.append([push((x, cy + (p.x - cy) * k, cz + (p.y - cz) * k), .0420 if p.x < y1 - .03 and abs(x) > .65 else .0300, y1 if mat == GREY else None) for p in q])
        loft(m, rings, mat)
    m.write(o, sharp_deg=40, weld=2e-5)
    # bolts: one on top of the crash pad, two on the panel face below the gauges and the glovebox
    top, _ = bvh(o)
    for n, p, d in (('C', (0, -1.795, 1.6), (0, 0, -1)), ('L', (-.800, -1.5, 1.165), (0, -1, 0)), ('R', (.800, -1.5, 1.165), (0, -1, 0))):
        s = O['Socket_Bolt_M6_Dash_' + n]
        h = top.ray_cast(Vector(p), Vector(d))
        nn = h[1] if h[1].dot(Vector(d)) < 0 else -h[1]
        place(s, frame(h[0], nn))
        print(f'  {s.name} {tuple(round(c, 4) for c in h[0])} axis {tuple(round(c, 3) for c in nn)}')
    hull_col('Col_Body_Dashboard', pts_of(o), [(1, -1.6, 0), (-1, -1.6, 0), (0, -1, 1), (0, -1, -1), (0, 1, -.35), (1.4, -1.4, 1), (-1.4, -1.4, 1)])


# ------------------------------------------------------------------ grille
LIP = (-.022, .008)  # frame lip 30 mm wide, lying on the skin around the opening
RECESS = .032


def grille():
    O = bpy.data.objects
    o = O['Part_Body_FrontGrille']
    bolts = [O[f'Socket_Bolt_M6_Grille_0{i}'] for i in range(1, 5)]
    m = Mesh()
    xz = corner_loop(GRILLE, GRILLE_R, [2, 2, 4, 4], [3, 3, 2, 3])
    loop = front_loop(xz)
    a, b = LIP
    ribbon(m, loop, [(a, .0012), (a + .0045, .0060), (b - .0110, .0060), (b, 0), (b + .012, -RECESS - .006), (b + .007, -RECESS - .006), (.0012, .0012)], BLK)
    # lattice: flat bars with a ridge behind, one layer 2 mm deeper so that every crossing is joined
    e = inset(loop, b + .0085)
    poly = [S(p.x, p.y) - N(p.x, p.y) * RECESS for p in e]
    poly = [(p.x, p.z) for p in poly]

    def y_at(x, z):
        s = s_of_x(abs(x), z)
        return S(s, z).y + RECESS / -N(s, z).y

    def clip(p, d):
        t = []
        for i in range(len(poly)):
            u, v = Vector(poly[i - 1]), Vector(poly[i])
            q = v - u
            c = d.cross(q)
            if abs(c) < 1e-9:
                continue
            k = (u - p).cross(d) / c
            if 0 <= k < 1:
                t.append((u - p).cross(q) / c)
        return (min(t), max(t)) if len(t) >= 2 else None
    n = 0
    pitch, slope = .0505, .82
    for sg in (1, -1):
        d = Vector((1, sg * slope)).normalized()
        for i in range(-14, 15):
            p = Vector(((i + .5) * pitch, .8175))
            c = clip(p, d)
            if not c or c[1] - c[0] < .012:
                continue
            nn, back = Vector((-d.y, d.x)) * .0026, 0.0 if sg > 0 else .0020
            r = []
            for t in c:
                q = p + d * t
                y = y_at(q.x, q.y) + back
                r.append([(q.x - nn.x, y, q.y - nn.y), (q.x + nn.x, y, q.y + nn.y), (q.x, y + .0050, q.y)])
            loft(m, r, BLK)
            n += 1
    o.matrix_world = Matrix.Translation(S(0, .82))
    m.write(o, sharp_deg=40)
    print('  grille bars', n)
    # bolts on the lip: 01/02 upper corners, 03/04 on the legs just above the bumper
    mid = inset(loop, -.0110)
    for k, s in enumerate(bolts):
        sg = 1 if world(s).translation.x > 0 else -1
        if k < 2:
            arc = [p for p in mid if p.x > .2 and p.y > .90]
            q = min(arc, key=lambda p: (p - Vector((s_of_x(.300, .934), .934))).length)
            q = Vector((q.x * sg, q.y))
        else:
            lo, hi = [max((p for p in mid if p.x * sg > .2 and f(p.y)), key=g) for f, g in
                      ((lambda z: z < .80, lambda p: p.y), (lambda z: z > .80, lambda p: -p.y))]
            q = lo.lerp(hi, (.742 - lo.y) / (hi.y - lo.y))
        place(s, frame(S(q.x, q.y) + N(q.x, q.y) * .0060, N(q.x, q.y)))
    hull_col('Col_Body_FrontGrille', pts_of(o), [(1, 0, .48), (-1, 0, .48), (1, -1, 0), (-1, -1, 0)])


def steering_wheel(dia=.425):
    """Rim to its real diameter (it was .461 and cut into the pillar), UVs, and the nut on the hub facing the driver."""
    o = bpy.data.objects['Part_Body_SteeringWheel']
    me = o.data
    co = [v.co for v in me.vertices]
    k = dia / (max(p.x for p in co) - min(p.x for p in co))
    for ob in [o] + [c for c in o.children if c.name.startswith('Col_')]:
        ob.data.transform(Matrix.Diagonal((k, k, 1, 1)))
    uv = me.uv_layers.get('UVMap') or me.uv_layers.new(name='UVMap')
    for p in me.polygons:
        a = max(range(3), key=lambda i: abs(p.normal[i]))
        i, j = [x for x in range(3) if x != a]
        for l in p.loop_indices:
            q = me.vertices[me.loops[l].vertex_index].co
            uv.data[l].uv = (q[i] / dia + .5, q[j] / dia + .5)
    me.update()
    s = bpy.data.objects['Socket_Bolt_M12_SteerWheel_Nut']
    M = world(o)
    r0 = min(math.hypot(v.co.x, v.co.y) for v in me.vertices)
    top = max(v.co.z for v in me.vertices if math.hypot(v.co.x, v.co.y) < r0 + .004)  # innermost ring of the hub
    s.matrix_parent_inverse = Matrix()
    s.matrix_basis = Matrix.Translation((0, 0, top))


def run():
    ws = windscreen()
    wipers(ws)
    fittings()
    dashboard()
    steering_wheel()
    grille()
