"""0A.7: side windows with their rubber, door mirrors, fuel flaps, cabin lamp height, fuel tanks under the new sills."""
import bpy
from uaz_contours import *
from uaz_tools import new_part, world

K, BLK, CHR, GLS = 'MAT_Body_KhakiGreen', 'MAT_Body_BlackTrim', 'MAT_Body_Chrome', 'MAT_Body_Glass'
CAV, HNG = 'MAT_Body_GrilleCavity', 'MAT_Body_HingeDark'

# ------------------------------------------------------------------ helpers


def collider(part, pts):
    """Convex Col_ child of `part` (identity local transform) around world points."""
    o = bpy.data.objects[part]
    nm = part.replace('Part_', 'Col_', 1)
    c = bpy.data.objects.get(nm)
    if c is None:
        c = bpy.data.objects.new(nm, bpy.data.meshes.new(nm))
        bpy.data.collections['COL_Colliders'].objects.link(c)
    c.parent = o
    c.matrix_parent_inverse, c.matrix_basis = Matrix(), Matrix()
    inv = world(o).inverted()
    bm = bmesh.new()
    vs = [bm.verts.new(inv @ Vector(p)) for p in pts]
    r = bmesh.ops.convex_hull(bm, input=vs)
    bmesh.ops.delete(bm, geom=[v for v in {*r['geom_interior'], *r['geom_unused']} if isinstance(v, bmesh.types.BMVert)], context='VERTS')
    bmesh.ops.dissolve_limit(bm, angle_limit=.002, verts=bm.verts, edges=bm.edges)
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    old, me = c.data, bpy.data.meshes.new(nm)
    bm.to_mesh(me)
    bm.free()
    c.data = me
    if old.users == 0:
        bpy.data.meshes.remove(old)
    me.name = nm
    return c


def loft(m, rows, mats):
    """Closed solid through equal rings of world points, both ends capped; mats: per band, then the two caps."""
    R = [[m.vert(p) for p in r] for r in rows]
    k, n, s0 = len(rows[0]), len(rows), len(m.f)
    for i in range(n - 1):
        for j in range(k):
            m.face([R[i][j], R[i][(j + 1) % k], R[i + 1][(j + 1) % k], R[i + 1][j]], mats[i])
    m.fan(R[0][::-1], mats[n - 1])
    m.fan(R[-1], mats[n])
    c = rows[0][0]
    vol = sum((m.v[f[0]] - c).dot((m.v[f[a]] - c).cross(m.v[f[a + 1]] - c)) for f in m.f[s0:] for a in range(1, len(f) - 1))
    if vol < 0:
        for i in range(s0, len(m.f)):
            m.f[i], m.uv[i] = m.f[i][::-1], m.uv[i][::-1]


# ------------------------------------------------------------------ side windows
# (u into the opening, w out of the body): crowned outer lip, then a slanted inner face that ends behind the cut edge.
# The last edge runs inside the steel, so the cut edge is buried in the rubber.
SEAL = [(-.009, -.003), (-.002, .0065), (.0165, .000), (.000, -.034)]
GLASS_W = -.008
SLIDER_Y = {2: .232, 3: 1.151}


def window_loop(w, side):
    """The shell's hole contour with coarser corners; straight runs split only where the skin curves."""
    l = side_loop(rounded(WIN[w], .060, 4), side)
    out = []

    def split(a, b, d=0):
        m = (a + b) / 2
        if d < 3 and (S(m.x, m.y) - (S(a.x, a.y) + S(b.x, b.y)) / 2).length > .003:
            return split(a, m, d + 1) + split(m, b, d + 1)
        return [a]
    for i, a in enumerate(l):
        out += split(a, l[(i + 1) % len(l)])
    return out


def pane(m, w, side):
    """Glass sheet in vertical bands, so reflections follow the bend; its rim sits in the rubber."""
    a, b, c, d = (Vector(p) for p in WIN[w])
    r, e = .060, .003
    k = r * (1 - math.sqrt(.5))
    st = [(0, e, r), (0, k + e * .7, k + e * .7), (0, r, e)]
    st += [(f, 0, e) for f in ((.25, .5, .75) if w == 4 else ())]
    st += [(1, -y, z) for _, y, z in st[2::-1]]
    ix = []
    for f, dy, dz in st:
        for z in (a.y + dz, c.y - dz):
            q = (z - a.y) / (c.y - a.y)
            y0, y1 = a.x + (d.x - a.x) * q, b.x + (c.x - b.x) * q
            y = (y1 if f else y0) + dy if f in (0, 1) else y0 + r + (y1 - y0 - 2 * r) * f
            s = side * s_of_y(y, z)
            ix.append((m.vert(S(s, z) + N(s, z) * GLASS_W, N(s, z)), (y, z)))
    for i in range(0, len(ix) - 2, 2):
        q = [ix[i], ix[i + 2], ix[i + 3], ix[i + 1]][::side]
        m.face([v for v, _ in q], GLS, [u for _, u in q])


def side_windows():
    for name, (side, w) in SIDE_GLASS.items():
        poly = WIN[w]
        yc, zc = sum(p[0] for p in poly) / 4, sum(p[1] for p in poly) / 4
        sc = side * s_of_y(yc, zc)
        o = new_part(name, loc=S(sc, zc) + N(sc, zc) * GLASS_W)
        m = Mesh()
        l = window_loop(w, side)
        pane(m, w, side)
        m.strip(l, SEAL, BLK)
        if w in SLIDER_Y:
            y = SLIDER_Y[w]
            bar = [Vector((side * s_of_y(y, z), z)) for z in (poly[0][1] + .003, poly[2][1] - .003)]
            m.strip(bar, [(-.012, -.018), (.012, -.018), (.012, -.003), (-.012, -.003)], BLK, closed=False)
        m.write(o)
        e = [Vector(p) for p in side_loop(poly, side)]
        collider(name, [S(p.x, p.y) + N(p.x, p.y) * (GLASS_W + d) for p in e for d in (-.008, .008)])


# ------------------------------------------------------------------ mirrors
EYE = Vector((.615, -1.050, 1.620))        # driver's eye
MIRROR_X, MIRROR_Y, MIRROR_Z = 1.136, -1.552, 1.482   # outer edge |x| and head centre: side view y -1.53, top view -1.58
MIRROR_W, MIRROR_H = .176, .240
FOOT_Y, FOOT_W = -1.620, .030              # foot on the sloping belt of the door, 57 mm behind its front edge
FOOT_Z = (1.250, 1.275, 1.300, 1.322)      # the plate bends on the same heights as the door skin
ARM_Z, BOLT_Z = 1.288, {'Top': 1.311, 'Bot': 1.264}


def mirror_aim(sg, rings):
    """Head frame (U, V, W3), centre C and rings of head points: the glass throws the driver's view straight back."""
    C = Vector((sg * 1.05, MIRROR_Y, MIRROR_Z))
    for _ in range(6):
        W3 = (Vector((sg * .06, 1, -.045)).normalized() - (C - EYE).normalized()).normalized()
        U = Vector((0, 0, 1)).cross(W3).normalized()
        V = W3.cross(U)
        R = [[U * p.x + V * p.y + W3 * q for p in l] for l, q in rings]
        C.x = sg * (MIRROR_X - max(sg * p.x for r in R for p in r))
    return U, V, W3, C, [[C + p for p in r] for r in R]


def mirrors():
    for sg, nm, dn in ((1, 'R', 'FR'), (-1, 'L', 'FL')):
        name = f'Part_Body_Mirror_{nm}'
        door = bpy.data.objects[f'Part_Body_Door_{dn}']
        m = Mesh()
        # foot plate bent over the belt of the door
        at = lambda dy, z: Vector((sg * s_of_y(FOOT_Y + dy, z), z))
        w, z = FOOT_W / 2, FOOT_Z
        lp = [at(-w, z[0]), at(w, z[0]), at(w, z[1]), at(w, z[2]), at(w - .006, z[3]), at(-w + .006, z[3]), at(-w, z[2]), at(-w, z[1])]
        m.panel(lp, thick=.0085, lift=.006, mat=HNG)
        # head: W3 = the way the glass looks
        a, b = MIRROR_W / 2, MIRROR_H / 2
        base = rounded([(-a, -b), (a, -b), (a, b), (-a, b)], .052, 4)
        U, V, W3, C, R = mirror_aim(sg, [(inset(base, d) if d else base, q) for d, q in ((.026, -.028), (0, -.011), (.003, .003), (.009, -.001))])
        loft(m, R, [BLK, BLK, BLK, BLK, CHR])
        # arm: one bent tube from the foot to the clamp on the back of the head
        p0 = at(0, ARM_Z)
        P, n = S(p0.x, p0.y), N(p0.x, p0.y)
        E = C - W3 * .040
        out = (U if U.x * sg > 0 else -U)
        b0, b1, b2, b3 = P + n * .002, P + n * .085, E - out * .095 - V * .004, E + out * .012
        bz = lambda t: b0 * (1 - t) ** 3 + b1 * 3 * t * (1 - t) ** 2 + b2 * 3 * t * t * (1 - t) + b3 * t ** 3
        m.tube([bz(t) for t in (0, .38, .60, .80, 1)], .008, HNG, 6)
        X = Matrix.Translation(E) @ Matrix((U, V, W3)).transposed().to_4x4()
        m.box((-.020, -.013, -.011), (.020, .013, .014), HNG, X)
        # hang it on the cab door: the origin sits in the middle of the mirror (the game puts its click box there)
        o = bpy.data.objects[name]
        o.parent = door
        o.matrix_parent_inverse = Matrix()
        o.matrix_basis = world(door).inverted() @ Matrix.Translation((sg * 1.020, -1.580, 1.440))
        bpy.context.view_layer.update()
        m.write(o)
        for k, bz_ in BOLT_Z.items():
            so = bpy.data.objects[f'Socket_Bolt_M6_Mirror_{nm}_{k}']
            q = at(0, bz_)
            nn = N(q.x, q.y)
            so.matrix_parent_inverse = Matrix()
            so.matrix_basis = world(o).inverted() @ Matrix.Translation(S(q.x, q.y) + nn * .006) @ nn.to_track_quat('Z', 'Y').to_matrix().to_4x4()
        print(name, 'on', door.name, 'centre', [round(c, 3) for c in C], 'yaw %.1f deg' % math.degrees(math.atan2(abs(W3.x), W3.y)))


# ------------------------------------------------------------------ fuel flaps
def fuel_flaps():
    a, b = .050, .085
    arch = [(a * math.cos(math.pi * i / 8), b - a + a * math.sin(math.pi * i / 8)) for i in range(9)]
    base = [(-a, -b), (a, -b), *arch]
    for sg, nm in ((1, 'R'), (-1, 'L')):
        name = f'Part_Body_FuelFlap_{nm}'
        yc, zc = FUEL_FLAP[sg]
        at = lambda p, q: (lambda s, z: S(s, z) + N(s, z) * q)(sg * s_of_y(yc + p[0], zc + p[1]), zc + p[1])
        o = new_part(name, loc=at((-a, 0), 0))
        m = Mesh()
        ring = lambda d, q: [at(p, q) for p in (inset(base, d) if d else base)]
        # dark 2 mm surround, then the panel standing 3 mm proud with a chamfered rim
        loft(m, [ring(-.002, -.002), ring(-.002, .0006), ring(0, .0006), ring(.0014, .0036)], [CAV, CAV, K, CAV, K])
        # finger tab at the free (rear) edge, folded outwards
        t = lambda y0, y1, h, q: [at((y0, -h), q), at((y1, -h), q), at((y1, h), q), at((y0, h), q)]
        loft(m, [t(.032, .0535, .012, .003), t(.040, .0555, .010, .0075)], [K, K, K])
        m.write(o)
        collider(name, [at((y, z), q) for y in (-a - .002, a + .006) for z in (-b - .002, b + .002) for q in (-.004, .009)])


# ------------------------------------------------------------------ cabin lamp and filler necks
def cabin_lamp():
    """Seat the lamp's base plate on the headliner (its rim half a millimetre into it)."""
    o, sh = bpy.data.objects['Part_Elec_CabinLamp'], bpy.data.objects['Part_Body_MainShell']
    M = world(o)
    top = max((M @ v.co).z for v in o.data.vertices)
    im = world(sh).inverted()
    z = []
    for x in (-.068, 0, .068):
        for y in (-.515, -.45, -.385):
            hit, p, *_ = sh.ray_cast(im @ Vector((x, y, 1.80)), im.to_3x3() @ Vector((0, 0, 1)))
            z.append((world(sh) @ p).z)
    d = min(z) + .0005 - top
    o.matrix_world = Matrix.Translation((0, 0, d)) @ M
    print('cabin lamp moved %.4f, headliner %.4f..%.4f' % (d, min(z), max(z)))


NECK_X, NECK_Z = .894, .706   # outermost |x| and top z of the filler cap: inside the skin, below the floor


def tank_box(name):
    """Box collider around a tank."""
    o = bpy.data.objects[name]
    A = [world(o) @ v.co for v in o.data.vertices]
    lo, hi = ([fn(p[k] for p in A) for k in range(3)] for fn in (min, max))
    collider(name, [(x, y, z) for x in (lo[0], hi[0]) for y in (lo[1], hi[1]) for z in (lo[2], hi[2])])


def filler_necks():
    """Tilt the neck and its cap up about the neck's root in the tank, then slide it in until it clears."""
    for sg, nm in ((1, 'Right'), (-1, 'Left')):
        name = f'Part_Fuel_Tank_{nm}'
        o = bpy.data.objects[name]
        M = world(o)
        bm = bmesh.new()
        bm.from_mesh(o.data)
        seen, neck, cap = set(), [], []
        for v in bm.verts:
            if v in seen:
                continue
            st, comp = [v], []
            seen.add(v)
            while st:
                q = st.pop()
                comp.append(q)
                for e in q.link_edges:
                    w = e.other_vert(q)
                    if w not in seen:
                        seen.add(w)
                        st.append(w)
            p = [M @ q.co for q in comp]
            if max(q.y for q in p) < .03 and min(q.y for q in p) > -.05 and max(q.z for q in p) > .65:
                (cap if min(q.z for q in p) > .60 else neck).extend(comp)
        P = {v: M @ v.co for v in neck + cap}
        if not cap or max(abs(p.x) for p in P.values()) < NECK_X + .002:
            bm.free()
            continue
        mid = lambda vs: (Vector(max(P[v][k] for v in vs) for k in range(3)) + Vector(min(P[v][k] for v in vs) for k in range(3))) / 2
        top = mid(cap)
        root = mid(neck) * 2 - top
        root.y = top.y
        ax = (top - root).normalized()
        f = None
        for deg in range(0, 60):
            R = Matrix.Rotation(-sg * math.radians(deg), 3, 'Y')
            q = [root + R @ (p - root) for p in P.values()]
            dz = min(0, NECK_Z - max(p.z for p in q))
            d = (R @ ax) * (dz / (R @ ax).z)
            if max(abs(p.x + d.x) for p in q) <= NECK_X:
                f = lambda p: root + R @ (p - root) + d
                break
        im = M.inverted()
        for v, p in P.items():
            v.co = im @ f(p)
        bm.to_mesh(o.data)
        bm.free()
        o.data.update()
        q = [f(P[v]) for v in cap]
        end = sum(q, Vector()) / len(q)
        print(name, 'neck tilted', deg, 'deg; cap centre', [round(c, 3) for c in end], 'max |x| %.3f top z %.3f' % (max(abs(p.x) for p in q), max(p.z for p in q)),
              'flap centre', (sg, FUEL_FLAP[sg]))
        tank_box(name)


TANK_X = .850   # outermost |x| of the left tank's weld seam: clear of the cargo sill's lip (.853) and riser


def tank_sill():
    """Narrow the left tank from outside: its outer wall, straps, strap bolts and filler neck move in past the cargo sill."""
    name = 'Part_Fuel_Tank_Left'
    o = bpy.data.objects[name]
    M = world(o)
    seam = [v for v in o.data.vertices if .435 < (M @ v.co).z < .455]
    d = -TANK_X - min((M @ v.co).x for v in seam)
    if d < 1e-4:
        return
    im = M.inverted()
    for v in o.data.vertices:
        p = M @ v.co
        if p.x < -.775:
            v.co = im @ (p + Vector((d, 0, 0)))
    o.data.update()
    for k in ('01', '02'):
        so = bpy.data.objects[f'Socket_Bolt_M8_TankStrap_L_{k}']
        so.matrix_basis = (M @ so.matrix_parent_inverse).inverted() @ Matrix.Translation((d, 0, 0)) @ world(so)
    tank_box(name)
    print(name, 'outer wall moved in %.4f' % d)


def run():
    side_windows()
    mirrors()
    fuel_flaps()
    cabin_lamp()
    filler_necks()
    tank_sill()
