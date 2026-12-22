"""0A.5 / 0A.8: everything of the old model that pierced the new floor, wheel tubs or nose skin, plus its colliders.

Old closed shells are read back from the mesh, moved piece by piece and written again; the doghouse, the
radiator shroud, lever boots, seat rails and floor mats are new. Top of floor .736, floor underside .715, top of tub .862."""
import bmesh
import bpy
from uaz_body import *
from uaz_tools import world, new_part, set_origin

O = bpy.data.objects
K, BLK, MAT, HNG = 'MAT_Body_KhakiGreen', 'MAT_Body_BlackTrim', 'MAT_Body_FloorMat', 'MAT_Body_HingeDark'
ZF, ZT, ZU = .7365, .8625, .7145  # resting on the floor, resting on a tub, touching the floor from below


# ------------------------------------------------------------------ old shells in, new mesh out
class Shell:
    """One connected piece of an old mesh, in world space."""

    def __init__(self, v, f, m, uv):
        self.v, self.f, self.m, self.uv = v, f, m, uv

    def lo(self, k):
        return min(p[k] for p in self.v)

    def hi(self, k):
        return max(p[k] for p in self.v)

    def mid(self, k):
        return (self.lo(k) + self.hi(k)) / 2

    def shift(self, x=0, y=0, z=0):
        d = Vector((x, y, z))
        self.v = [p + d for p in self.v]
        return self

    def map(self, fn):
        self.v = [Vector(fn(p)) for p in self.v]
        return self


def shells(o):
    M, me = world(o), o.data
    root = list(range(len(me.vertices)))

    def find(a):
        while root[a] != a:
            root[a] = root[root[a]]
            a = root[a]
        return a
    for e in me.edges:
        a, b = find(e.vertices[0]), find(e.vertices[1])
        root[max(a, b)] = min(a, b)
    uvl = me.uv_layers.active
    grp = {}
    for p in me.polygons:
        grp.setdefault(find(p.vertices[0]), []).append(p)
    out = []
    for r in sorted(grp):
        ix, v, f, mt, uv = {}, [], [], [], []
        for p in grp[r]:
            for i in p.vertices:
                if i not in ix:
                    ix[i] = len(v)
                    v.append(M @ me.vertices[i].co)
            f.append([ix[i] for i in p.vertices])
            mt.append(me.materials[p.material_index].name)
            uv.append([tuple(uvl.data[l].uv) for l in p.loop_indices] if uvl else None)
        out.append(Shell(v, f, mt, uv))
    return out


def emit(m, s):
    """Add a shell to a Mesh: outward, open ends capped, N-gons split into quads."""
    cnt = {}
    for f in s.f:
        for a, b in zip(f, f[1:] + f[:1]):
            cnt[(a, b)] = 1
    nxt = {b: a for a, b in cnt if (b, a) not in cnt}
    f_, m_, uv_ = [list(f) for f in s.f], list(s.m), list(s.uv)
    while nxt:
        a = next(iter(nxt))
        ring = [a]
        while nxt.get(ring[-1], a) != a:
            ring.append(nxt.pop(ring[-1]))
        nxt.pop(ring[-1], None)
        if len(ring) > 2:
            f_.append(ring)
            m_.append(s.m[0])
            uv_.append(None)
    c = s.v[0]
    vol = sum((s.v[f[0]] - c).dot((s.v[f[i]] - c).cross(s.v[f[i + 1]] - c)) for f in f_ for i in range(1, len(f) - 1))
    ix = [m.vert(p) for p in s.v]
    for f, mt, uv in zip(f_, m_, uv_):
        i = [ix[k] for k in f]
        if vol < 0:
            i, uv = i[::-1], uv and uv[::-1]
        m.fan(i, mt) if len(i) > 4 else m.face(i, mt, uv)


def write(name, sh=(), m=None):
    m = m or Mesh()
    for s in sh:
        emit(m, s)
    bpy.context.view_layer.update()
    m.write(O[name])


def put(name, loc, down=False):
    """Place a socket (its bolt follows) at a world point, local +Z up or down."""
    o = O[name]
    M = Matrix.Translation(Vector(loc)) @ (Matrix.Rotation(math.pi, 4, 'X') if down else Matrix())
    o.matrix_basis = (world(o.parent) @ o.matrix_parent_inverse).inverted() @ M


def carry(name, d):
    """Move a part and all its children."""
    o = O[name]
    b = Matrix.Translation(Vector(d)) @ world(o)
    o.matrix_basis = (world(o.parent) @ o.matrix_parent_inverse).inverted() @ b if o.parent else b
    bpy.context.view_layer.update()


def sheet(m, V, F_, t, mat, centre):
    """Closed solid from an open sheet (points, faces); the thickness goes towards `centre`."""
    bm = bmesh.new()
    vs = [bm.verts.new(v) for v in V]
    for f in F_:
        bm.faces.new([vs[i] for i in f])
    bmesh.ops.remove_doubles(bm, verts=bm.verts, dist=1e-5)
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    c = Vector(centre)
    if sum((f.calc_center_median() - c).dot(f.normal) * f.calc_area() for f in bm.faces) < 0:
        bmesh.ops.reverse_faces(bm, faces=bm.faces)
    bm.normal_update()
    bm.verts.index_update()
    a = [m.vert(v.co) for v in bm.verts]
    b = []
    for v in bm.verts:
        k = min(v.normal.dot(f.normal) for f in v.link_faces)  # keep the wall thickness at folded edges
        p = v.co - v.normal * t / max(.5, k)
        p.z = max(p.z, ZF)
        b.append(m.vert(p))
    for f in bm.faces:
        i = [v.index for v in f.verts]
        m.face([a[k] for k in i], mat)
        m.face([b[k] for k in reversed(i)], mat)
    for e in bm.edges:
        if len(e.link_faces) == 1:
            l = e.link_loops[0]
            i, j = l.vert.index, l.link_loop_next.vert.index
            m.face([a[j], a[i], b[i], b[j]], mat)
    bm.free()


# ------------------------------------------------------------------ frame
def ladder():
    """Rails drop to z <= .70 over both axles; every body mount now carries the floor."""
    sh = shells(O['Part_Frame_Ladder'])
    out = []
    rub = {s.mid(1): s for s in sh if s.m[0] == 'MAT_UAZ_Bushing_Rubber' and abs(s.hi(0) - s.lo(0) - .048) < .002 and s.mid(0) > 0}
    mounts = sorted(rub)  # rubber pad y: -1.82 -1.24 -.58 .18 1.02 1.88
    for s in sh:
        x, y, sg = abs(s.mid(0)), s.mid(1), (1 if s.mid(0) > 0 else -1)
        ly, lx = s.hi(1) - s.lo(1), s.hi(0) - s.lo(0)
        if ly > 3:  # rail: lower the top flange at the kick-ups, chamfer the front horn, keep the bottom flange
            sec = {}
            for p in s.v:
                sec.setdefault(round(p.y, 3), []).append(p.z)

            def rail(p):
                z = sec[round(p.y, 3)]
                t, mid = max(z), (max(z) + min(z)) / 2
                if p.z < mid:
                    return p
                if p.y < -2:
                    return p.x, -1.986, p.z - (t - .553)
                return p.x, p.y, p.z - max(0, t - .64) * .43
            s.map(rail)
        elif y < -2 and lx < .1 and s.lo(1) < -2.05:  # front horn under the skin edge
            s.map(lambda p: (p.x, p.y, .509 + (p.z - .511) * .0445 / .098))
        elif 1.2 < y < 1.3 and s.lo(0) < 0 < s.hi(0) or (1.2 < y < 1.3 and x < .37):  # rear shock crossmember and its feet
            s.shift(z=-.022)
        elif -1.1 < y < -1.04 and s.lo(2) > .65:  # front shock towers
            s.map((lambda p: (p.x, p.y, p.z - (.101 if p.z > .73 else .062))) if s.hi(2) > .79 else (lambda p: (p.x, p.y, p.z - .096)))
        else:
            m = next((q for q in mounts if abs(q - y) < .003 and .40 < x < .64 and s.lo(2) > .53), None)
            if m is not None:
                # the pad inside the front tub and the one in the rear wheel well carried nothing: move them under solid floor
                dy, dx = {-1.24: (-.16, -.048), 1.02: (-.365, 0)}.get(round(m, 2), (0, 0))
                top = rub[m].lo(2)
                if s.m[0] == 'MAT_UAZ_Bushing_Rubber':
                    s.shift(sg * dx, dy, ZU - s.hi(2))
                else:
                    px = rub[m].mid(0) + dx
                    zb = s.lo(2) - {-1.24: .060, 1.02: .060}.get(round(m, 2), 0)
                    lo, hi = min(abs(p.x) for p in s.v), max(abs(p.x) for p in s.v)
                    mid = s.mid(2)

                    def gus(p):  # tapered gusset bracket: wide at the rail, just the pad seat on top
                        a = lo + (abs(p.x) - lo) * (px + .030 - lo) / (hi - lo)
                        if p.z < mid:
                            return sg * a, p.y + dy, p.z - s.lo(2) + zb
                        a = px - .030 + (a - lo) * .060 / (px + .030 - lo)
                        return sg * a, m + dy + (p.y - m) * .84, ZU - .021 - (s.hi(2) - p.z)
                    s = Shell([Vector(gus(p)) for p in s.v], s.f, s.m, s.uv)
        out.append(s)
    write('Part_Frame_Ladder', out)
    for side, sg in (('L', -1), ('R', 1)):
        for n, y in (('15', .18), ('105', .655), ('182', 1.88)):
            put(f'Socket_Bolt_M10_BodyMount_{side}_{n}', (sg * .621, y, ZF))
    # tow hooks hang under the horns, below the skin and the bumper
    for c in ('FL', 'FR'):
        n = f'Part_Frame_TowHook_{c}'
        write(n, [s.map(lambda p: (p.x, p.y, 1.1195 - p.z)) for s in shells(O[n])])
        sg = -1 if c == 'FL' else 1
        for i, y in ((1, -2.005), (2, -1.960)):
            put(f'Socket_Bolt_M12_TowHook_{c}_0{i}', (sg * .35, y, .4945), down=True)


def shocks():
    """Front pair: shorter tube, upper eye .682 on the lowered bracket. The lower eye stays on the axle."""
    for c, sg in (('FL', -1), ('FR', 1)):
        n = f'Part_Susp_Shock_{c}'
        sh = shells(O[n])
        eyes = sorted((s for s in sh if s.m[0] == 'MAT_UAZ_Bushing_Rubber'), key=lambda s: s.mid(2))
        A, B = (Vector((s.mid(0), s.mid(1), s.mid(2))) for s in eyes)
        dz = -.096
        B1 = B + Vector((0, 0, dz))
        L = B.z - A.z
        for s in sh:
            if s is eyes[1]:
                s.shift(z=dz)
            elif s is not eyes[0]:
                tube = 'Shock' in s.m[0]

                def f(p):
                    t = (p.z - A.z) / L
                    r = p - A.lerp(B, t)
                    # tube: lower end stays, upper end follows the eye; rod: only its hidden end follows
                    t0, t1 = (s.lo(2) - A.z) / L, (s.hi(2) - A.z) / L
                    k = (t - t0) / (t1 - t0)
                    L1 = B1.z - A.z
                    z0, z1 = s.lo(2), s.hi(2) + (dz if tube else -.045)
                    return A.lerp(B1, (z0 + (z1 - z0) * k - A.z) / L1) + Vector((r.x, r.y, 0))
                s.v = [f(p) for p in s.v]
        write(n, sh)
        k = O[f'Socket_Bolt_M12_Shock_{c}_Top']
        M = world(k)
        M.translation.z += dz
        k.matrix_basis = (world(k.parent) @ k.matrix_parent_inverse).inverted() @ M


# ------------------------------------------------------------------ levers and linkage
LEVERS = {'Part_Drive_GearLever': ((.375, -1.295), (0, 0), (.042, .055), .036, .017, ('Socket_Bolt_M6_GearLeverBoot', .033, -.046)),
          'Part_Drive_TransferLever_4WD': ((.375, -1.105), (-.0395, -.070), (.029, .037), .022, .012, ('Socket_Bolt_M6_TFLever4WD', -.020, -.028)),
          'Part_Drive_TransferLever_LowRange': ((.42, -1.035), (-.046, -.060), (.029, .037), .022, .012, ('Socket_Bolt_M6_TFLeverLow', .020, -.028))}


def levers():
    for n, ((x, y), (dx, dy), (hx, hy), r0, r1, (sk, bx, by)) in LEVERS.items():
        carry(n, (dx, dy, ZF - .745))
        sh = [s for s in shells(O[n]) if s.hi(2) > .86]  # stem and knob; the boot is new
        m = Mesh()
        x, y = x + dx, y + dy
        m.box((x - hx, y - hy, ZF), (x + hx, y + hy, ZF + .004), HNG, bevel=.0015)
        p = [(0, ZF + .003), (r0, ZF + .003)]
        for i in range(4):  # bellows
            r, z = r0 + (r1 - r0) * i / 4, ZF + .008 + .092 * i / 4
            p += [(r, z), (r - .0035, z + .015)]
        p += [(r1, ZF + .100), (r1 - .003, ZF + .104), (0, ZF + .104)]
        m.revolve([(r, z) for r, z in p], MAT, Matrix.Translation((x, y, 0)), 14)
        write(n, sh, m)
        put(sk, (x + bx, y + by, ZF + .004))
    # shift linkage: base plate between the rail and the floor, pivots on the inner side of the rail
    out = []
    piv = [(-1.26, (.355, -1.26), .300, -1.255), (-1.07, (.365, -1.07), .300, -1.165), (-1.0, (.42, -1.0), .300, -1.075)]
    for s in shells(O['Part_Drive_ShiftLinkage']):
        lx, ly, lz = (s.hi(k) - s.lo(k) for k in range(3))
        if s.lo(1) < -1.28 and ly > .3 and s.lo(0) > .29 and lz < .03:  # base plate
            a, b = [(s.lo(k), s.hi(k)) for k in range(3)], [(.279, .440), (-1.345, -1.045), (.7035, .7125)]
            s.map(lambda p: [b[k][0] + (p[k] - a[k][0]) / (a[k][1] - a[k][0]) * (b[k][1] - b[k][0]) for k in range(3)])
        elif lx > .29 and lz < .05 and ly < .06:  # cross bar to the engine side
            s.map(lambda p: (min(p.x, .318), p.y, p.z))
        elif lx < .05 and ly < .05 and s.hi(1) < -.9:  # pivot blocks and their shafts
            q = min(piv, key=lambda q: abs(q[0] - s.mid(1)))
            d = (q[2] - q[1][0], q[3] - q[1][1])
            s.map(lambda p: (p.x + d[0], p.y + d[1], .705 if p.z > .72 else p.z))
        elif s.lo(1) < -.95 and ly > .3:  # rods: only their front ends move
            q = min(piv, key=lambda q: (abs(q[0] - s.lo(1) - .003), abs(q[0] - s.lo(1))))
            y0, y1 = s.lo(1), s.hi(1)
            d = (q[2] - q[1][0], q[3] - q[1][1])
            s.map(lambda p: (p.x + d[0] * (y1 - p.y) / (y1 - y0), p.y + d[1] * (y1 - p.y) / (y1 - y0), p.z))
        out.append(s)
    write('Part_Drive_ShiftLinkage', out)
    for i, x, y in ((1, .3205, -1.231), (2, .427, -1.215), (3, .427, -1.062)):
        put(f'Socket_Bolt_M8_ShiftLink_0{i}', (x, y, ZF))
    # hand brake: 75 mm back, clear of the low range lever, on a foot plate that shows its bolts
    n = 'Part_Lever_Handbrake'
    carry(n, (0, .075, ZF - .735))
    m = Mesh()
    m.box((.366, -.823, ZF), (.404, -.667, ZF + .005), HNG, bevel=.0015)
    write(n, shells(O[n]), m)
    for i, y in ((1, -.809), (2, -.681)):
        put(f'Socket_Bolt_M8_HBLever_0{i}', (.385, y, ZF + .005))
    carry('Part_Lever_FuelTankSelector', (0, 0, ZF - .727))


# ------------------------------------------------------------------ seats, battery, mats
def seats():
    for n, sg in (('Part_Body_Seat_Driver', 1), ('Part_Body_Seat_Passenger', -1)):
        keep = [s for s in shells(O[n]) if not (s.lo(2) < .80 and s.m[0] == HNG)]  # the old legs stood in the wheel well
        m = Mesh()
        off = 0 if sg > 0 else -.030  # the passenger seat brushed the doghouse
        for s in keep:
            if s.m[0] != BLK:  # the recliner knob already sits next to the door
                s.shift(off)
        for x in (.535, .715):
            x = x * sg + off
            m.box((x - .020, -1.478, ZT), (x + .020, -.952, ZT + .006), HNG, bevel=.002)
            m.box((x - .011, -1.440, ZT + .005), (x + .011, -.990, .896), HNG, bevel=.003)
        write(n, keep, m)
        for i, x, y in ((1, .535, -1.462), (2, .715, -1.462), (3, .535, -.968), (4, .715, -.968)):
            if sg < 0:
                x = {.535: -.745, .715: -.565}[x]  # 01 and 03 are the -X pair on both seats
            put(f"Socket_Bolt_M8_{n[10:]}_0{i}", (x, y, ZT + .006))
    for c, sg in (('L', -1), ('R', 1)):
        n = f'Part_Body_Seat_RearBench_{c}'
        carry(n, (0, .17, 0))  # clears the cargo door and puts the middle legs on the tub, the end legs on the floor
        sh, m = shells(O[n]), Mesh()
        for s in sh:
            if s.lo(2) < .74:
                x, y = s.mid(0), s.mid(1)
                z = ZT if 1.0 < y < 1.5 else ZF
                a = x - sg * .006 if z == ZT and abs(x) > .7 else (x + sg * .016 if abs(x) < .7 else x)
                yc = y + (.006 if y > 1.5 else -.006)
                m.box((a - .028, yc - .028, z), (a + .028, yc + .028, z + .005), HNG)
                lo = s.lo(2)
                s.map(lambda p: (p.x, p.y, p.z if p.z > .9 else p.z - lo + z + .003))
        write(n, sh, m)
        for e, y in (('F', .655), ('R', 1.780)):
            put(f'Socket_Bolt_M8_RearBench_{c}_{e}', (sg * .529, y, ZF + .005))
    # battery: from inside the front tub to the floor right behind the driver's tub
    d = (0, .135, ZF - .745)
    for n in ('Part_Elec_Battery_12V', 'Conn_Battery_Pos', 'Conn_Battery_Neg'):
        carry(n, d)
    # rubber mats: only the footwell in front of the tub is flat floor
    for c, sg in (('L', -1), ('R', 1)):
        n = f'Part_Body_FloorMat_{c}'
        m = Mesh()
        a, b = sorted((sg * .446, sg * .642))
        m.box((a, -1.945, ZF), (b, -1.640, ZF + .005), MAT, bevel=.002)
        for i in range(12):
            y = -1.930 + i * .0248
            m.sweep([Vector((a + .010, y + .005, ZF)), Vector((b - .010, y + .005, ZF))], [(Vector((0, 1, 0)), Vector((0, 0, 1)))] * 2,
                    [(-.005, .004), (.005, .004), (.003, .008), (-.003, .008)], MAT, closed=False)
        write(n, (), m)
        set_origin(O[n], ((a + b) / 2, -1.7925, ZF))


# ------------------------------------------------------------------ doghouse lid and radiator shroud
X0, X1, Y0, Y1, YF, RC = -.409, .300, -1.452, -.680, -1.4185, .0335


def bounds(z):
    t = max(0, (z - ZF) / (1.35 - ZF))
    u = max(0, (z - 1.174) / .176)
    return X0 + .010 * u, X1 - .028 * u, Y0 + .047 * u, Y1 - .060 * t


def doghouse():
    old = shells(O['Part_Body_EngineDoghouse'])
    top_pad = [s for s in old if s.m[0] == MAT]
    handle = [s for s in old if s.m[0] == 'MAT_Body_Chrome']
    m = Mesh()
    # base outline, counter-clockwise from the front end of the +X wall
    q = [(X1, YF)]
    for cx, cy, a0 in ((X1 - RC, Y1 - RC, 0), (X0 + RC, Y1 - RC, 90), (X0 + RC, Y0 + RC, 180), (X1 - RC, Y0 + RC, 270)):
        q += [(cx + RC * math.cos(math.radians(a0 + 22.5 * i)), cy + RC * math.sin(math.radians(a0 + 22.5 * i))) for i in range(5)]
    q = [Vector(p) for i, p in enumerate(q) if i == 0 or (Vector(p) - Vector(q[i - 1])).length > 1e-6]
    if (q[-1] - q[0]).length < 1e-6:
        q.pop()
    n = len(q)
    S_ = [0.0]
    for i in range(n):
        S_.append(S_[-1] + (q[(i + 1) % n] - q[i]).length)
    L = S_[-1]
    ic = next(i for i, p in enumerate(q) if abs(p.x - X0) < 1e-6 and p.y < -1)  # front end of the -X wall
    ir = next(i for i, p in enumerate(q) if abs(p.y - Y1) < 1e-6)              # start of the straight rear wall

    def P(s, z):
        i = min(n - 1, max(0, bisect.bisect_right(S_, s) - 1))
        p = q[i].lerp(q[(i + 1) % n], (s - S_[i]) / (S_[i + 1] - S_[i]))
        x0, x1, y0, y1 = bounds(z)
        return Vector((x0 + (p.x - X0) / (X1 - X0) * (x1 - x0), y0 + (p.y - Y0) / (Y1 - Y0) * (y1 - y0), z))

    def s_side(y, z):  # +X wall
        _, _, y0, y1 = bounds(z)
        return Y0 + (y - y0) / (y1 - y0) * (Y1 - Y0) - YF

    def s_rear(x, z):
        x0, x1, _, _ = bounds(z)
        return S_[ir] + (q[ir].x - (X0 + (x - x0) / (x1 - x0) * (X1 - X0)))
    B0, B1, BZ = -1.014, -.866, .862
    loop = [(0, ZF)] + [(s_side(y, z), z) for y, z in ((B0, ZF), (B0, BZ), (B1, BZ), (B1, ZF))]
    loop += [(S_[i], ZF) for i in range(1, ir + 1)]
    ax, az, ar = .259, .946, .074  # the tunnel cover of the shell passes through the rear wall
    arch = [(ax, ZF), (ax, .80)] + [(ax - ar + ar * math.cos(math.radians(15 * i)), az - ar + ar * math.sin(math.radians(15 * i))) for i in range(7)]
    arch += [(-x, z) for x, z in arch[::-1]]
    loop += [(s_rear(x, z), z) for x, z in arch]
    loop += [(S_[i], ZF) for i in range(ir + 1, ic + 1)]
    zl = 1.174
    loop += [(S_[i], zl) for i in range(ic, n + 1)] + [(L, 1.26)]
    loop += [(S_[i], 1.35) for i in range(n, -1, -1)] + [(0, 1.26), (0, zl)]
    pts = [(S_[i], z) for i in range(n + 1) for z in (1.174, 1.26)]
    pts += [(S_[i], z) for i in [*range(0, ir + 1), *range(ir + 1, ic + 1)] for z in (.80, .86, .95) if i]
    Q, T = triangulate(loop, (), pts, .006)
    V = [P(p.x, p.y) for p in Q]
    F_ = [tuple(t) for t in T]
    # rounded shoulder and flat top
    base = [P(S_[i], 1.35).to_2d() for i in range(n)]
    prev = None
    for z, d in ((1.35, 0), (1.366, .0035), (1.379, .0115), (1.3865, .022)):
        r = [Vector((p.x, p.y, z)) for p in (inset(base, d) if d else base)]
        b = len(V)
        V += r
        if prev is not None:
            F_ += [(prev + i, prev + (i + 1) % n, b + (i + 1) % n, b + i) for i in range(n)]
        prev = b
    C, T = triangulate([(p.x, p.y) for p in V[prev:]], (), [(x, y) for x in (-.2, 0) for y in (-1.2, -.95)], .02)
    b = len(V)
    V += [Vector((p.x, p.y, 1.3865)) for p in C]
    F_ += [tuple(b + i for i in t) for t in T]
    sheet(m, V, F_, .004, K, (-.055, -1.07, 1.0))
    # stiffening band along the base
    up = Vector((0, 0, 1))

    def band(path):
        path = [Vector((*p, ZF)) for p in path]
        fr = []
        for i in range(len(path)):
            t = (path[min(i + 1, len(path) - 1)] - path[max(i - 1, 0)]).normalized()
            fr.append((Vector((t.y, -t.x, 0)), up))
        m.sweep(path, fr, [(-.002, 0), (.004, 0), (.004, .015), (.002, .018), (-.002, .018)], K, closed=False)
    band([(X1, YF), (X1, -1.019)])
    band([(X1, -.861)] + [tuple(p) for p in q[1:ir + 1]] + [(ax + .001, Y1)])
    band([(-ax - .001, Y1)] + [tuple(p) for p in q[ir + 1:ic + 1]])
    # rubber lip around the tunnel cover
    pa = [Vector((x, bounds(z)[3] - .002, z)) for x, z in arch]
    fr = []
    for i in range(len(pa)):
        t = pa[min(i + 1, len(pa) - 1)] - pa[max(i - 1, 0)]
        fr.append((Vector((-t.z, 0, t.x)).normalized(), Vector((0, 1, 0))))
    m.sweep(pa, fr, [(-.004, -.006), (.0034, -.006), (.0034, .005), (-.004, .005)], BLK, closed=False)
    # pocket over the oil filter
    prof = lambda d: [(.350 - d, ZF), (.350 - d, .824 - d), (.3475 - d, .832 - d), (.341 - d, .838 - d), (.2985, .866 - d)]
    rows = [(-1.018, .009), (-1.0155, .003), (-1.009, 0), (-.871, 0), (-.8645, .003), (-.862, .009)]
    V, F_ = [], []
    for y, d in rows:
        V += [(x, y, z) for x, z in prof(d)]
    F_ += [(5 * i + j, 5 * i + j + 1, 5 * i + j + 6, 5 * i + j + 5) for i in range(5) for j in range(4)]
    for y, d in (rows[0], rows[-1]):
        C, T = triangulate([(.2985, ZF)] + prof(d), (), (), .01)
        b = len(V)
        V += [(p.x, y, p.y) for p in C]
        F_ += [tuple(b + i for i in t) for t in T]
    sheet(m, V, F_, .0035, K, (.31, -.94, .77))
    # bolt lugs
    for (a, b), y in (((.2985, .323), -1.39), ((.2985, .323), -.76), ((-.432, -.4075), -1.39), ((-.432, -.4075), -.76)):
        m.box((a, y - .012, ZF), (b, y + .012, ZF + .004), K, bevel=.0015)
    write('Part_Body_EngineDoghouse', top_pad + handle, m)
    for i, x, y in ((1, -.421, -1.39), (2, -.421, -.76), (3, .312, -1.39), (4, .312, -.76)):
        put(f'Socket_Bolt_M6_Doghouse_0{i}', (x, y, ZF + .004))
    # toggle latches on the wall, with a foot that carries the bolt
    for i, sg, dx in ((1, 1, .0125), (2, 1, .0125), (3, -1, -.0095), (4, -1, -.0095)):
        nm = f'Part_Doghouse_Latch_{i}'
        carry(nm, (dx, 0, ZF - .735))
        s = shells(O[nm])
        y = -1.30 if i in (1, 3) else -.82
        a, b = (.3045, .3225) if sg > 0 else (-.4315, -.4135)
        f = Mesh()
        f.box((a, y - .018, ZF), (b, y + .042, ZF + .004), 'MAT_Body_Chrome', bevel=.0012)
        write(nm, s, f)
        put(f'Socket_Bolt_M6_DoghouseLatch_{i}', ((a + b) / 2, y + .031, ZF + .004))


def wall(m, path, top, r, t, centre):
    """Upright sheet-metal wall on the floor along a 2D path; top: [(distance from the path end, z)] steps."""
    p = [Vector(path[0])]
    for i in range(1, len(path) - 1):
        a, b, c = Vector(path[i - 1]), Vector(path[i]), Vector(path[i + 1])
        u, v = (a - b).normalized() * r, (c - b).normalized() * r
        p += [b + u * (1 - k / 5) ** 2 + v * (k / 5) ** 2 for k in range(6)]
    p.append(Vector(path[-1]))
    s = [0.0]
    for a, b in zip(p, p[1:]):
        s.append(s[-1] + (b - a).length)
    L = s[-1]
    steps = sorted((max(0.0, L - d), z) for d, z in top)  # (from this distance on, height)
    loop = [(u, ZF) for u in s]
    for i in range(len(steps) - 1, -1, -1):
        d, z = steps[i]
        e = steps[i + 1][0] if i + 1 < len(steps) else L
        loop += [(e, z)] + [(u, z) for u in reversed(s) if d + 1e-6 < u < e - 1e-6] + [(d, z)]

    def P(u, z):
        i = min(len(s) - 2, max(0, bisect.bisect_right(s, u) - 1))
        q = p[i].lerp(p[i + 1], (u - s[i]) / (s[i + 1] - s[i]))
        return Vector((q.x, q.y, z))
    Q, T = triangulate(loop, (), [(u, z) for u in s for z in (.90, 1.04)], .008)
    sheet(m, [P(a.x, a.y) for a in Q], T, t, K, centre)


def shroud():
    """Fixed sheet-metal box from the doghouse lid to the firewall: it covers the radiator bay cut out of the floor."""
    m = Mesh()
    yb, yd, ye = -1.9595, -1.736, -1.424  # firewall, step under the dashboard, joint with the lid
    top = [(9, 1.160), (yd - yb, 1.120), (-1.800 - yb, 1.098)]
    c = (-.05, -1.70, .95)
    for path in ([(X0, ye), (X0, yb)], [(X1, ye), (X1, -1.6745), (.412, -1.6745), (.412, yb)]):
        wall(m, path, top, .010, .004, c)
    # pressed lid with a chamfered edge
    o = [(X0 - .002, ye), (X0 - .002, yd), (.414, yd), (.414, -1.6725), (X1 + .002, -1.6725), (X1 + .002, ye)]
    o = rounded(o, [0, .010, .010, .010, .004, 0], 3)
    ch = inset(o, .005)
    rings = [[Vector((p.x, p.y, z)) for p in l] for l, z in ((o, 1.158), (o, 1.165), (ch, 1.170))]
    ix = [[m.vert(p) for p in r] for r in rings]
    k = len(o)
    ccw = sum(o[i - 1].x * o[i].y - o[i].x * o[i - 1].y for i in range(k)) > 0
    for a, b in ((0, 1), (1, 2)):
        for i in range(k):
            f = [ix[a][i], ix[a][(i + 1) % k], ix[b][(i + 1) % k], ix[b][i]]
            m.face(f if ccw else f[::-1], K)
    for l, z, up in ((ch, 1.170, True), (o, 1.158, False)):
        Q, T = triangulate(l, (), (), .01)
        v = [m.vert((p.x, p.y, z)) for p in Q]
        for t in T:
            m.face([v[i] for i in (t if up else t[::-1])], K)
    for y in (-1.648, -1.568, -1.488):
        m.box((-.365, y, 1.168), (.255, y + .016, 1.1735), K, bevel=.0025)
    # drop and shelf that close the slot in front of the dashboard face, just above the fan shroud
    m.box((X0 + .003, yd, 1.138), (.409, yd + .004, 1.159), K)
    m.box((X0 + .003, -1.7565, 1.137), (.409, yd + .001, 1.141), K)
    # rubber seal behind the joint with the lid
    x0, x1 = X0 + .0055, X1 - .0055
    path = [Vector((x1, -1.4215, ZF)), Vector((x1, -1.4215, 1.1575)), Vector((x0, -1.4215, 1.1575)), Vector((x0, -1.4215, ZF))]
    r2, h = math.sqrt(2), Vector((0, 1, 0))
    fr = [(Vector((-1, 0, 0)), h), (Vector((-1, 0, -1)), h), (Vector((1, 0, -1)), h), (Vector((1, 0, 0)), h)]
    m.sweep(path, fr, [(0, -.014), (.007, -.014), (.007, .016), (0, .016)], BLK, closed=False)
    m.box((X0 + .012, -1.4515, 1.169), (X1 - .012, -1.4475, 1.1725), BLK)
    for a, b in ((-.433, -.4075), (.4105, .436)):
        m.box((a, -1.712, ZF), (b, -1.688, ZF + .004), K, bevel=.0015)
    new_part('Part_Body_RadiatorShroud', loc=(-.055, -1.700, ZF))
    write('Part_Body_RadiatorShroud', (), m)
    bpy.context.view_layer.update()
    for i, x in ((5, -.421), (6, .4245)):
        s = O[f'Socket_Bolt_M6_Doghouse_0{i}']
        s.parent = O['Part_Body_RadiatorShroud']
        s.matrix_parent_inverse = Matrix()
        put(s.name, (x, -1.70, ZF + .004))
    # the fuse box and its terminal hung across the shroud wall
    for n in ('Part_Elec_FuseBox', 'Conn_FuseBox'):
        carry(n, (-.066, 0, 0))


# ------------------------------------------------------------------ colliders
AXES = [(1, 0, 0), (0, 1, 0), (0, 0, 1)]
EDGES = [(1, 1, 0), (1, -1, 0), (1, 0, 1), (1, 0, -1), (0, 1, 1), (0, 1, -1)]


def collider(part, extra=(), pad=.001, keep=None):
    """Convex proxy: the box around the part, cut by the support planes of the `extra` directions."""
    p = O[part]
    n = 'Col_' + part[5:]
    c = O.get(n)
    if c is None:
        c = O.new(n, bpy.data.meshes.new(n))
        bpy.data.collections['COL_Colliders'].objects.link(c)
        c.hide_render = True
        c.parent = p
    pts = [v.co for v in p.data.vertices if keep is None or keep(v.co)]
    bm = bmesh.new()
    lo, hi = [min(q[k] for q in pts) - pad for k in range(3)], [max(q[k] for q in pts) + pad for k in range(3)]
    bmesh.ops.create_cube(bm, size=1)
    for v in bm.verts:
        v.co = [(lo[k] + hi[k]) / 2 + v.co[k] * (hi[k] - lo[k]) for k in range(3)]
    for d in extra:
        for sg in (1, -1):
            a = Vector(d).normalized() * sg
            h = max(a.dot(q) for q in pts) + pad
            r = bmesh.ops.bisect_plane(bm, geom=[*bm.verts, *bm.edges, *bm.faces], plane_co=a * h, plane_no=a, clear_outer=True)
            e = [x for x in r['geom_cut'] if isinstance(x, bmesh.types.BMEdge)]
            if e:
                bmesh.ops.holes_fill(bm, edges=e)
    r = bmesh.ops.convex_hull(bm, input=bm.verts)
    bmesh.ops.delete(bm, geom=[v for v in bm.verts if not v.link_faces], context='VERTS')
    bmesh.ops.dissolve_limit(bm, angle_limit=.01, verts=bm.verts, edges=bm.edges)
    bmesh.ops.triangulate(bm, faces=bm.faces)
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    me = bpy.data.meshes.new(n)
    bm.to_mesh(me)
    bm.free()
    old = c.data
    c.data = me
    if old.users == 0:
        bpy.data.meshes.remove(old)
    me.name = n
    c.matrix_parent_inverse = Matrix()
    c.matrix_basis = Matrix()


def colliders():
    for n in ('Part_Frame_Ladder', 'Part_Frame_TowHook_FL', 'Part_Frame_TowHook_FR', 'Part_Drive_GearLever', 'Part_Drive_TransferLever_4WD',
              'Part_Drive_TransferLever_LowRange', 'Part_Elec_Battery_12V', 'Part_Susp_Shock_FL', 'Part_Susp_Shock_FR'):
        collider(n)
    # the shroud is an open duct: only its driver-side wall is a click target, so the radiator inside stays reachable
    collider('Part_Body_RadiatorShroud', keep=lambda q: q.x > .055 + .395)
    for n in ('Part_Body_Seat_Driver', 'Part_Body_Seat_Passenger', 'Part_Body_Seat_RearBench_L', 'Part_Body_Seat_RearBench_R',
              'Part_Lever_Handbrake', 'Part_Body_EngineDoghouse'):
        collider(n, EDGES)
    collider('Part_Body_MainShell', EDGES)


def run():
    ladder()
    shocks()
    levers()
    seats()
    doghouse()
    shroud()
    for c in ('FL', 'FR', 'RL', 'RR'):  # nine leaves of every spring were inside out
        write(f'Part_Susp_LeafSpring_{c}', shells(O[f'Part_Susp_LeafSpring_{c}']))
    bpy.context.view_layer.update()
    colliders()
    bpy.context.view_layer.update()
