"""0A.6: headlights, turn signals, tail lamps, bumpers and number plates on the new skin.

The tow hooks are turned under the frame horns by a7_chassis.ladder(); the bumper gussets here leave room for them."""
import os
import tempfile

import bpy
from uaz_contours import *
from uaz_tools import anchor, bvh, new_part, remove, tris, world

BLK, CHR, AMB, RED = 'MAT_Body_BlackTrim', 'MAT_Body_Chrome', 'MAT_Body_Amber', 'MAT_Body_RedLens'
LENS, WHITE, PLATE = 'MAT_Body_Headlight', 'MAT_Body_GaugeFace', 'MAT_Body_Plate'
PLATE_TEXT = 'БХ 0452 КА'  # fictional
UP = Vector((0, 0, 1))
O = bpy.data.objects
_skin = None


# ------------------------------------------------------------------ helpers
def seat(p, d, sink=.0008):
    """Point where a ray from `p` along `d` meets the real (triangulated) shell, sunk slightly into it."""
    h = _skin.ray_cast(p, d, .6)[0]
    if h is None:
        raise RuntimeError(f'no skin under {tuple(p)}')
    return h + d * sink


def frame(p, n):
    """Matrix with local Z along `n` and local Y as close to world up as it gets."""
    n = n.normalized()
    x = UP.cross(n).normalized()
    M = Matrix((x, n.cross(x), n)).transposed().to_4x4()
    M.translation = p
    return M


def place(o, M):
    """Set the world matrix through the parent, without a depsgraph update."""
    b = world(o.parent) @ o.matrix_parent_inverse if o.parent else Matrix()
    o.matrix_basis = b.inverted() @ M


def part(name, loc):
    """Existing or new module 04 part with its origin at `loc`."""
    o = new_part(name)
    o.parent = None
    o.matrix_parent_inverse = Matrix()
    o.matrix_basis = Matrix.Translation(loc)
    bpy.context.view_layer.update()
    return o


def child(o, parent):
    o.parent = parent
    o.matrix_parent_inverse = Matrix()
    o.matrix_basis = Matrix()


def socket(name, parent, p, axis, like):
    """Socket_<name> on `parent` with its Bolt_ child; new ones copy the pair called `like`."""
    s, b = O.get('Socket_' + name), O.get(name)
    if s is None:
        s, b = O['Socket_' + like].copy(), O[like].copy()
        s.name, b.name = 'Socket_' + name, name
        for q in (s, b):
            for c in parent.users_collection:
                c.objects.link(q)
        child(b, s)
    if s.parent is not parent:
        child(s, parent)
    place(s, frame(Vector(p), Vector(axis)))
    return s


def collider(name, parent, pts):
    """Convex hull of world points as the Col_ child of `parent` (identity local transform)."""
    o = O.get(name)
    if o is None:
        o = bpy.data.objects.new(name, bpy.data.meshes.new(name))
        bpy.data.collections['COL_Colliders'].objects.link(o)
        o.display_type, o.hide_render, o.hide_viewport = 'WIRE', True, True
    child(o, parent)
    inv = world(parent).inverted()
    bm = bmesh.new()
    for p in pts:
        bm.verts.new(inv @ Vector(p))
    r = bmesh.ops.convex_hull(bm, input=bm.verts)
    bmesh.ops.delete(bm, geom=list({g for g in r['geom_interior'] + r['geom_unused'] if isinstance(g, bmesh.types.BMVert)}), context='VERTS')
    bmesh.ops.dissolve_limit(bm, angle_limit=.001, verts=bm.verts, edges=bm.edges)
    bmesh.ops.triangulate(bm, faces=bm.faces)
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    old, me = o.data, bpy.data.meshes.new(name)
    bm.to_mesh(me)
    bm.free()
    o.data = me
    if old.users == 0:
        bpy.data.meshes.remove(old)
    me.name = name


def corners(lo, hi, M=None):
    p = [Vector((x, y, z)) for x in (lo[0], hi[0]) for y in (lo[1], hi[1]) for z in (lo[2], hi[2])]
    return [M @ q for q in p] if M else p


def outward(m, start, ref=None):
    """Turn the faces added since `start` outwards: by signed volume, or towards `ref` for an open sheet."""
    v = 0.0
    c = m.v[m.f[start][0]]
    for f in m.f[start:]:
        for a in range(1, len(f) - 1):
            p, q, r = (m.v[i] for i in (f[0], f[a], f[a + 1]))
            v += (q - p).cross(r - p).dot(ref) if ref else (p - c).dot((q - c).cross(r - c))
    if v < 0:
        for i in range(start, len(m.f)):
            m.f[i], m.uv[i] = m.f[i][::-1], m.uv[i][::-1]
            m.fn[i] = m.fn[i][::-1] if m.fn[i] else None


def lathe(m, rings, mats, pole0=None, pole1=None, loop=False):
    """Join rings of (point, normal or None). mats: one per band, then one per pole. Poles: (point, normal)."""
    k, start = len(rings[0]), len(m.f)
    ix = [[m.vert(p) for p, _ in r] for r in rings]
    nn = [[n for _, n in r] for r in rings]

    def face(q, ns, mat):
        m.face(q, mat)
        m.fn[-1] = [Vector(n) for n in ns] if all(n is not None for n in ns) else None
    n = len(rings)
    for i in range(n if loop else n - 1):
        j = (i + 1) % n
        for a in range(k):
            b = (a + 1) % k
            face([ix[i][a], ix[i][b], ix[j][b], ix[j][a]], [nn[i][a], nn[i][b], nn[j][b], nn[j][a]], mats[i])
    for e, (pole, r) in enumerate(((pole0, 0), (pole1, n - 1))):
        if pole:
            c = m.vert(pole[0])
            for a in range(k):
                b = (a + 1) % k
                q = ([ix[r][b], ix[r][a], c], [nn[r][b], nn[r][a], pole[1]])
                face(q[0] if r == 0 else q[0][1::-1] + [c], q[1] if r == 0 else q[1][1::-1] + [pole[1]], mats[len(mats) - 2 + e])
    return start


def prism(m, M, loop, base, top, mat, bevel=0.0, cap=None, back=True):
    """Solid over a convex 2D contour in the frame M: `base` height per point, flat top, bevelled edge."""
    start, k = len(m.f), len(loop)
    ring = lambda l, h: [m.vert(M @ Vector((p.x, p.y, h[i] if isinstance(h, list) else h))) for i, p in enumerate(l)]
    R_ = [ring(loop, base), ring(loop, top - bevel)]
    if bevel:
        R_.append(ring(inset(loop, bevel), top))
    for a, b in zip(R_, R_[1:]):
        for i in range(k):
            j = (i + 1) % k
            m.face([a[i], a[j], b[j], b[i]], mat)
    n0 = len(m.f)
    m.fan(R_[-1], cap or mat)
    n1 = len(m.f)
    if back:
        m.fan(R_[0][::-1], mat)
    outward(m, start)
    return n0, n1


def rrect(w, h, r, seg, c=(0, 0)):
    return rounded([(c[0] - w / 2, c[1] - h / 2), (c[0] + w / 2, c[1] - h / 2), (c[0] + w / 2, c[1] + h / 2),
                    (c[0] - w / 2, c[1] + h / 2)], r, seg)


# ------------------------------------------------------------------ front lamps
FWD = Vector((0, -1, 0))
LIP = -2.0620        # front plane of the black hood ring, which stands on the floor of the dish
RIM = -2.0570        # plane of the lens rim
NECK = -2.0195       # back of the bowl; the plug behind the bulb just clears the firewall at y -1.968
R_HOOD, R_LENS, R_BOWL = .0975, .0763, .0735
FOCAL = (R_BOWL ** 2 - .0185 ** 2) / (4 * (NECK - RIM - .001))


def headlight(sg, sfx):
    x, z, _ = HEADLIGHT
    x *= sg
    seg = 26
    ang = [2 * math.pi * (k + .5) / seg for k in range(seg)]
    rad = [Vector((math.cos(a), 0, math.sin(a))) for a in ang]
    at = lambda r, y: [Vector((x, y, z)) + d * r for d in rad]
    skin = lambda r: [seat(Vector((x, -2.4, z)) + d * r, -FWD).y for d in rad]
    mix = lambda a, b: [(d * a + FWD * b).normalized() for d in rad]
    o = part('Part_Body_Headlight_' + sfx, Vector((x, RIM, z)))
    m = Mesh()
    # black hood: its foot follows the skin all the way round, its lip is flat and faces straight ahead
    y1, y0 = skin(R_HOOD), skin(.0890)
    foot = [(p.xz, y) for p, y in zip(at(R_HOOD, 0), y1)]
    foot = [Vector((q.x, y, q.y)) for q, y in foot]
    back = [Vector((p.x, b + (b - a) * .0090 / .0085 + .001, p.z)) for p, a, b in zip(at(.0800, 0), y1, y0)]
    rings = [list(zip(foot, mix(1, .1))), list(zip(at(.0957, LIP + .0050), mix(1, .35))), list(zip(at(.0915, LIP), mix(.3, 1))),
             list(zip(at(.0803, LIP + .0006), mix(-.15, 1))), [(p, None) for p in back]]
    s = lathe(m, rings, [BLK] * 5, loop=True)
    outward(m, s)
    # chrome bezel and parabolic bowl: one closed solid with a neck for the bulb
    y_v = RIM + .001 + R_BOWL ** 2 / (4 * FOCAL)
    par = lambda r: y_v - r * r / (4 * FOCAL)
    pn = lambda r: mix(-r, 2 * FOCAL)
    none = lambda pts: [(p, None) for p in pts]
    rings = [none(at(.0790, RIM + .008)), list(zip(at(.0778, RIM - .002), mix(.35, 1))), list(zip(at(R_BOWL, RIM + .001), pn(R_BOWL)))]
    rings += [list(zip(at(r, par(r)), pn(r))) for r in (.054, .035, .0185)]
    rings += [none(at(.0195, par(.0185) + .0026)), none(at(.051, par(.051) + .0035))]
    s = lathe(m, rings, [CHR] * 8, loop=True)
    outward(m, s)
    # clear domed lens, a single sheet facing out
    R_, h = .42, lambda r: math.sqrt(.42 ** 2 - r * r) - math.sqrt(.42 ** 2 - R_LENS ** 2)
    ln = lambda r: mix(r / R_, math.sqrt(1 - (r / R_) ** 2))
    s = lathe(m, [list(zip(at(r, RIM - .0004 - h(r)), ln(r))) for r in (R_LENS, .045)], [LENS] * 3,
              pole1=(Vector((x, RIM - .0004 - h(0), z)), FWD))
    outward(m, s, FWD)
    m.write(o)
    a = math.radians(-90)
    p = Vector((x + .0859 * math.cos(a), LIP + .0003, z + .0859 * math.sin(a)))
    socket('Bolt_M6_Headlight_' + sfx, o, p, FWD, 'Bolt_M6_Headlight_L')
    anchor('Anchor_Headlight_' + sfx, o.name, (x, RIM - .0004 - h(0), z))
    # bulb flange against the back of the neck (flange front = origin - 2 mm), plug on the bulb pins
    y = NECK + .0030 + .002
    place(O['Part_UMZ417_HeadlightBulb_' + sfx], Matrix.Translation((x, y, z)))
    place(O['Conn_Headlight_' + sfx], Matrix.Translation((x, y + .027, z)))
    return o


def signal(sg, sfx):
    x, z = SIGNAL
    x *= sg
    seg = 20
    rad = [Vector((math.cos(2 * math.pi * (k + .5) / seg), 0, math.sin(2 * math.pi * (k + .5) / seg))) for k in range(seg)]
    at = lambda r, y: [Vector((x, y, z)) + d * r for d in rad]
    mix = lambda a, b: [(d * a + FWD * b).normalized() for d in rad]
    foot = [seat(Vector((x, -2.4, z)) + d * .057, -FWD) for d in rad]
    y = min(p.y for p in foot) - .009
    o = part('Part_Body_TurnSignal_' + sfx, Vector((x, y, z)))
    m = Mesh()
    rings = [list(zip(foot, mix(1, .1))), list(zip(at(.0555, y + .002), mix(1, .5))), list(zip(at(.0505, y), mix(.2, 1))),
             list(zip(at(.0480, y - .009), mix(1, .35))), list(zip(at(.030, y - .0185), mix(.42, 1)))]
    back = sum((p.y for p in foot)) / seg + .0012
    s = lathe(m, rings, [BLK, BLK, AMB, AMB, BLK, AMB], pole0=(Vector((x, back, z)), None), pole1=(Vector((x, y - .0215, z)), FWD))
    outward(m, s)
    m.write(o)
    # lens screw near the top edge, square to the dome there
    socket('Bolt_M6_TurnSig_' + sfx, o, (x, y - .0140, z + .039), (0, -.88, .47), 'Bolt_M6_TurnSig_L')
    return o


# ------------------------------------------------------------------ tail lamps
def taillight(sg, sfx):
    """Two-colour lamp over a round reflector, as in the rear blueprint. Outline z .777 .. 1.113."""
    x, z = TAIL
    s = sg * s_of_x(x, z, True)
    yaw = math.radians(19)
    n = Vector((sg * math.sin(yaw), math.cos(yaw), 0))
    M = frame(S(s, z), n)
    o = part('Part_Body_Taillight_' + sfx, S(s, z))
    m = Mesh()
    zc = .9925 - z
    foot = lambda l: [(M.inverted() @ seat(M @ Vector((p.x, p.y, .15)), -n)).z for p in l]
    base = rrect(.106, .238, .022, 2, (0, zc))
    hb = foot(base)
    top = max(hb) + .007
    prism(m, M, base, hb, top, BLK)
    for mat, a, b in ((AMB, .020, .108), (RED, -.108, -.020)):
        prism(m, M, rrect(.086, b - a, .012, 1, (0, zc + (a + b) / 2)), top - .001, top + .017, mat, .004)
    m.box((-.043, zc - .0185, top - .001), (.043, zc + .0185, top + .011), WHITE, M)
    # round reflector below
    seg, c = 14, Vector((0, .820 - z))
    circ = lambda r: [c + Vector((math.cos(2 * math.pi * (k + .5) / seg), math.sin(2 * math.pi * (k + .5) / seg))) * r for k in range(seg)]
    hf = foot(circ(.042))
    t2 = max(hf) + .008
    st = len(m.f)
    a = [m.vert(M @ Vector((p.x, p.y, h))) for p, h in zip(circ(.042), hf)]
    b = [m.vert(M @ Vector((p.x, p.y, t2))) for p in circ(.036)]
    apex = m.vert(M @ Vector((c.x, c.y, t2 + .008)))
    for i in range(seg):
        j = (i + 1) % seg
        m.face([a[i], a[j], b[j], b[i]], BLK)
        m.face([b[i], b[j], apex], RED)
    m.fan(a[::-1], BLK)
    outward(m, st)
    m.write(o, sharp_deg=50)
    socket('Bolt_M6_Taillight_' + sfx, o, M @ Vector((0, zc, top + .011)), n, 'Bolt_M6_Taillight_L')
    # plug behind the lamp, against the inner face of the skin
    q = M @ Vector((0, zc, 0))
    i = seat(q + n * .15, -n, 0)
    place(O['Conn_Taillight_' + sfx], Matrix.Translation(i - n * .044) @ Matrix.Rotation(-sg * yaw, 4, 'Z'))
    return o


# ------------------------------------------------------------------ bumpers
def c_bar(m, path, nrm, z0, z1, depth, web=.0055, r=.010, slot=None):
    """C-section swept along a plan path of the front face. slot: (segment, half width, half height) hole in the web."""
    zc, h = (z0 + z1) / 2, (z1 - z0) / 2
    prof = [(-h, -depth), (-h, -r), (-h + r, 0), (h - r, 0), (h, -r), (h, -depth),
            (h - web, -depth), (h - web, -r - .0005), (-h + web, -r - .0005), (-h + web, -depth)]
    pn = [(-1, 0), (-1, .12), (-.12, 1), (.12, 1), (1, .12), (1, 0)]
    st = len(m.f)
    k, R_, L = len(prof), [], [0.0]
    for p, q in zip(path, path[1:]):
        L.append(L[-1] + (q - p).length)
    for p, n in zip(path, nrm):
        R_.append([m.vert(Vector((p.x, p.y, zc + u)) + n * w) for u, w in prof])
    per = [0.0]
    for a, b in zip(prof, prof[1:] + prof[:1]):
        per.append(per[-1] + math.hypot(b[0] - a[0], b[1] - a[1]))
    vn = lambda i, j: (UP * pn[j][0] + nrm[i] * pn[j][1]).normalized()
    for i in range(len(path) - 1):
        for j in range(k):
            j2 = (j + 1) % k
            q = [R_[i][j], R_[i][j2], R_[i + 1][j2], R_[i + 1][j]]
            if slot and i == slot[0] and j in (2, 7):
                P = [m.v[a] for a in q]
                c, e, d = sum(P, Vector()) / 4, (P[3] - P[0]).normalized(), (P[1] - P[0]).normalized()
                H = [m.vert(c + e * a * slot[1] + d * b * slot[2]) for a, b in ((-1, -1), (-1, 1), (1, 1), (1, -1))]
                for a in range(4):
                    b = (a + 1) % 4
                    m.face([q[a], q[b], H[b], H[a]], BLK)
                    if j == 2:
                        c4 = [vn(i, 2), vn(i, 3), vn(i + 1, 3), vn(i + 1, 2)]
                        m.fn[-1] = [c4[a], c4[b], FWD, FWD]
                if j == 2:
                    front = H
                else:   # the inner web runs the other way in u
                    H = [H[1], H[0], H[3], H[2]]
                    for a in range(4):
                        b = (a + 1) % 4
                        m.face([front[a], front[b], H[b], H[a]], BLK)
                continue
            m.face(q, BLK, [(L[i], per[j]), (L[i], per[j + 1]), (L[i + 1], per[j + 1]), (L[i + 1], per[j])])
            if j < 5:
                m.fn[-1] = [vn(i, j), vn(i, j2), vn(i + 1, j2), vn(i + 1, j)]
    for r_, flip in ((R_[0], True), (R_[-1], False)):
        for q in ((0, 1, 8, 9), (1, 2, 8), (2, 3, 7, 8), (3, 4, 7), (4, 5, 6, 7)):
            q = [r_[a] for a in q]
            m.face(q[::-1] if flip else q, BLK)
    outward(m, st)


def plate_yz(m, x0, x1, poly):
    """Flat plate cut in the side view; poly is a hexagon of (y, z) given so that 0-1-2-5 and 2-3-4-5 are convex."""
    st = len(m.f)
    a, b = ([m.vert((x, y, z)) for y, z in poly] for x in (x0, x1))
    for q in ((0, 1, 2, 5), (2, 3, 4, 5)):
        m.face([a[i] for i in q][::-1], BLK)
        m.face([b[i] for i in q], BLK)
    for i in range(6):
        j = (i + 1) % 6
        m.face([a[i], a[j], b[j], b[i]], BLK)
    outward(m, st)


FRONT_Y, FB = -2.145, (.598, .712)
_face = []       # plan polyline of the front bumper face, -X end first


def face_at(x):
    """Point and outward normal of the front bumper face at `x` (z = 0)."""
    a, b = next((a, b) for a, b in zip(_face, _face[1:]) if a.x <= x <= b.x)
    t = (b - a).normalized()
    return a.lerp(b, (x - a.x) / (b.x - a.x)), Vector((t.y, -t.x, 0))


def bumper_front():
    o = part('Part_Body_Bumper_Front', Vector((0, FRONT_Y, .655)))
    half = []
    s_end = s_of_y(-1.885, FB[1])
    for i, s in enumerate([s_of_x(x, FB[1]) for x in (.24, .52, .70, .79, .85)] + [s_end]):
        n = N(s, FB[1])
        n.z = 0
        n.normalize()
        p = S(s, FB[1]) + n * (.068 + .018 * smooth(.6, 1, s / s_end))
        if i == 0:
            p.y, n = FRONT_Y, (n + FWD).normalized()
        half.append((Vector((p.x, p.y, 0)), n))
    mir = lambda v: Vector((-v.x, v.y, v.z))
    P = [(mir(p), mir(n)) for p, n in half[::-1]] + half
    _face[:] = [p for p, _ in P]
    m = Mesh()
    c_bar(m, [p for p, _ in P], [n for _, n in P], *FB, .043, slot=(5, .034, .010))
    # gussets from the lower flange, under the shell skirt, along the outer web of the frame horns
    for sg in (1, -1):
        a, b = sorted((sg * .3835, sg * .3915))
        plate_yz(m, a, b, [(-1.950, .513), (-1.950, .546), (-2.052, .546), (-2.100, .5985), (-2.128, .5985), (-2.075, .513)])
    m.write(o)
    for sg, sfx in ((-1, 'L'), (1, 'R')):
        xb = sg * .3875
        p, n = face_at(xb)
        socket('Bolt_M8_BumperF_' + sfx, o, p + Vector((0, 0, .633)), n, 'Bolt_M8_BumperF_L')
    pts = [p for p, _ in P] + [P[0][0] - P[0][1] * .043, P[-1][0] - P[-1][1] * .043]
    pts = [pts[i] for i in (0, 1, 3, 5, 6, 8, 10, 11, 12, 13)]
    collider('Col_Body_Bumper_Front', o, [Vector((p.x, p.y, z)) for p in pts for z in FB])
    return o


REAR_Y, RB = 2.150, (.534, .644)
# plan of the rear bumper face, |x|, y and direction of its normal in degrees off straight back (top view drawing)
REAR_PLAN = [(.438, REAR_Y, 0), (.690, REAR_Y, 4), (.790, 2.131, 17), (.872, 2.096, 36), (.915, 2.047, 63), (.923, 2.010, 82)]
STUBS = [(.472, .526, REAR_Y - .005), (.362, .386, REAR_Y - .0385), (.134, .158, REAR_Y - .0385)]


def bumper_rear():
    """Two outer pieces wrapped round the body corners and two short inner ones beside the hitch, each on stubs off the last cross-member."""
    o = part('Part_Body_Bumper_Rear', Vector((0, REAR_Y, .589)))
    m = Mesh()
    zc = sum(RB) / 2
    for sg in (1, -1):
        P = [(Vector((sg * x, y, 0)), Vector((sg * math.sin(math.radians(a)), math.cos(math.radians(a)), 0))) for x, y, a in REAR_PLAN]
        c_bar(m, [p for p, _ in P], [n for _, n in P], *RB, .043)
        M = frame(Vector((sg * .259, REAR_Y - .040, zc)), Vector((0, 1, 0)))
        prism(m, M, rrect(.318, RB[1] - RB[0], .020, 1), 0.0, .040, BLK, .005)
        for x0, x1, y1 in STUBS:
            a, b = sorted((sg * x0, sg * x1))
            m.box((a, 2.0775, zc - .030), (b, y1, zc + .030), BLK)
    m.write(o)
    for sg, sfx in ((-1, 'L'), (1, 'R')):
        socket('Bolt_M8_BumperR_' + sfx, o, (sg * .499, REAR_Y, zc), (0, 1, 0), 'Bolt_M8_BumperR_L')
    hull = [(.810, REAR_Y), (.925, 2.055), (.925, 2.008), (.878, 2.0015)]
    collider('Col_Body_Bumper_Rear', o, [Vector((s * x, y, z)) for s in (1, -1) for x, y in hull for z in RB])
    return o


# ------------------------------------------------------------------ number plates
def plate_material():
    from PIL import Image, ImageDraw, ImageFont
    w, h = 512, 112
    im = Image.new('RGB', (w * 4, h * 4), (226, 227, 222))
    d = ImageDraw.Draw(im)
    d.rounded_rectangle((14, 14, w * 4 - 15, h * 4 - 15), 40, outline=(22, 22, 24), width=12)
    font = next((p for p in ('/usr/share/fonts/liberation/LiberationSans-Bold.ttf', '/usr/share/fonts/TTF/DejaVuSans-Bold.ttf')
                 if os.path.exists(p)), None)
    f = ImageFont.truetype(font, 380) if font else ImageFont.load_default(380)
    b = d.textbbox((0, 0), PLATE_TEXT, font=f)
    t = Image.new('L', (b[2] - b[0], b[3] - b[1]), 0)
    ImageDraw.Draw(t).text((-b[0], -b[1]), PLATE_TEXT, font=f, fill=255)
    t = t.resize((1610, 292), Image.LANCZOS)
    x, y = (w * 4 - 1610) // 2, (h * 4 - 292) // 2
    im.paste((120, 121, 118), (x + 7, y + 7), t)  # pressed edge
    im.paste((22, 22, 24), (x, y), t)
    im = im.resize((w, h), Image.LANCZOS)
    path = os.path.join(tempfile.mkdtemp(), 'uaz_plate.png')
    im.save(path, optimize=True)
    old = bpy.data.images.get('uaz_plate')
    if old:
        bpy.data.images.remove(old)
    img = bpy.data.images.load(path)
    img.name = 'uaz_plate'
    img.pack()
    img.filepath = '//uaz_plate.png'
    os.remove(path)
    mat = bpy.data.materials.get(PLATE) or bpy.data.materials.new(PLATE)
    nt = mat.node_tree
    nt.nodes.clear()
    out, bsdf, tex = (nt.nodes.new(k) for k in ('ShaderNodeOutputMaterial', 'ShaderNodeBsdfPrincipled', 'ShaderNodeTexImage'))
    tex.image = img
    bsdf.inputs['Roughness'].default_value, bsdf.inputs['Metallic'].default_value = .38, 0.0
    nt.links.new(tex.outputs['Color'], bsdf.inputs['Base Color'])
    nt.links.new(bsdf.outputs['BSDF'], out.inputs['Surface'])
    out.location, tex.location = (300, 0), (-320, 0)


PW, PH, PT = .520, .112, .003


def plate_mesh(m, M):
    """Plate in the frame M: x to the reader's right, y up, z outwards; the front face is at z = 0."""
    s0 = len(m.f)
    n0, n1 = prism(m, M, rrect(PW, PH, .010, 2), -PT, 0.0, PLATE, .001)
    inv = M.inverted()
    for i in range(s0, len(m.f)):
        if n0 <= i < n1:
            m.uv[i] = [(q.x / PW + .5, q.y / PH + .5) for q in (inv @ m.v[v] for v in m.f[i])]
        else:
            m.uv[i] = [(.004, .02)] * len(m.f[i])  # plain ground colour


def plate_front():
    """Off centre on the driver side, above the crank slot, lower third on the bumper, as in the photo."""
    x, h = .178, .236
    t = (face_at(x + h)[0] - face_at(x - h)[0]).normalized()
    n = Vector((t.y, -t.x, 0))
    c = Vector((x, FRONT_Y, 0))
    c += n * max((p - c).dot(n) for p in [face_at(x + PW / 2 * k / 8)[0] for k in range(-8, 9)] + _face[5:8])
    c.z = .672 + PH / 2
    M = frame(c + n * (PT + .0004), n)
    o = part('Part_Body_Plate_Front', M.translation)
    m = Mesh()
    plate_mesh(m, M)
    P = [(k, M @ Vector((a, -.038, 0)), a) for k, a in ((1, -h), (2, h))]
    for k, q, a in P:
        d = (M.inverted() @ (face_at(q.x)[0] + UP * q.z)).z
        m.box((a - .010, -.046, d - .0006), (a + .010, -.030, -PT + .0002), BLK, M)  # rubber distance piece
    m.write(o)
    for k, q, _ in P:
        socket(f'Bolt_M6_PlateFront_0{k}', o, q, n, 'Bolt_M6_Headlight_L')
    collider('Col_Body_Plate_Front', o, corners((-PW / 2, -PH / 2, -PT), (PW / 2, PH / 2, 0), M))
    return o


def plate_rear():
    door = O['Part_Body_RearDoor_R']
    x, z = .345, .950
    s = s_of_x(x, z, True)
    c, n = S(s, z), N(s, z)
    M = frame(c, n)
    inv = M.inverted()
    hi = max((inv @ S(s_of_x(x + a * PW / 2, z + b * PH / 2, True), z + b * PH / 2)).z for a in (-1, -.5, 0, .5, 1) for b in (-1, 0, 1))
    M = frame(c + n * (hi + .008), n)
    inv = M.inverted()
    o = part('Part_Body_Plate_Rear', M.translation)
    m = Mesh()
    plate_mesh(m, M)
    P = []
    for k, a in ((1, -.236), (2, .236)):
        q = M @ Vector((a, 0, 0))
        d = (inv @ S(s_of_x(q.x, q.z, True), q.z)).z
        m.box((a - .010, -.010, d - .0006), (a + .010, .010, -PT + .0002), BLK, M)   # rubber distance piece
        P.append(q)
    m.write(o)
    # keep the world place while hanging it on the door leaf
    W_ = o.matrix_basis.copy()
    child(o, door)
    place(o, W_)
    bpy.context.view_layer.update()
    for k, q in enumerate(P, 1):
        socket(f'Bolt_M6_PlateRear_0{k}', o, q, n, 'Bolt_M6_Headlight_L')
    collider('Col_Body_Plate_Rear', o, corners((-PW / 2, -PH / 2, -.0075), (PW / 2, PH / 2, 0), M))
    return o


def run():
    global _skin
    _skin = bvh(O['Part_Body_MainShell'])[0]
    remove(['Part_Frame_Bumper_Front', 'Part_Frame_Bumper_Rear'])
    r = [headlight(1, 'L'), headlight(-1, 'R'), signal(1, 'L'), signal(-1, 'R'), taillight(-1, 'L'), taillight(1, 'R'),
         bumper_front(), bumper_rear()]
    plate_material()
    r += [plate_front(), plate_rear()]
    print({o.name: tris(o) for o in r})
