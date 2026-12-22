"""0B.9 / 0B.10 / 0B.5: rear bay, partition, folding table, rear lamp and doghouse bulges.

The body shell is added to: the new closed solids are appended with bmesh, so the old vertices, faces and exact
corner normals stay as they were. Three things change in the old shell: the steering input hole in the floor plate,
the two stacked tunnel covers of 0A (rebuilt as one) and 4 mm off the inner face of the +X cab door flange, which
clipped the ammeter. The radiator shroud is notched for the open glovebox lid. Seats and benches already pass (check_b3), so they are not touched."""
import bisect
import math

import bmesh
import bpy
from mathutils import Matrix, Vector

from uaz_body import Mesh, S, s_of_x, triangulate, inset
from uaz_tools import world, new_part
from common import add_socket, collider, box_points

O = bpy.data.objects
K, GREY, BLK, CHR = 'MAT_Body_KhakiGreen', 'MAT_Body_DashGrey', 'MAT_Body_BlackTrim', 'MAT_Body_Chrome'
VINYL, PLY, FLOOR = 'MAT_Body_SeatVinyl', 'MAT_Body_Plywood', 'MAT_Body_FloorMat'

PART_Y0, PART_Y1, PART_Z1 = -.655, -.640, 1.30       # partition behind the front seats
# Folding table. The game turns it -1.57 * p about +X (it hangs down behind the partition) and the leg another
# -1.57 * p about its own X. So the leg swings forward twice as fast: it has to be short, and it cannot reach the
# tunnel cover (its foot would dip into it at the start of the fold). A fixed forked stanchion on the tunnel receives it.
HINGE = Vector((0, -.590, 1.211))                     # table axis (along X), 50 mm behind the partition
TABLE_W, TABLE_D, TABLE_T = .28, .26, .009            # half width, depth, half thickness
TABLE_E = .040                                        # middle of the slab above the axis (it hangs on ears)
PIVOT = HINGE + Vector((0, .22, TABLE_E - .019))      # top of the table leg
LEG_END = PIVOT.z - .188                              # foot bottom
HOLE_R = .0375                                        # steering input hole in the floor
RING_R = .0435                                        # its grommet ring: the shroud's step wall is .044 from the axis
SEAL_R = .029                                         # the grommet's inner lip, just outside the box's input neck
LUG_DY = -.045                                        # the shroud's +X floor lug moves forward, off the hole
LAMP_Y = 1.2
PLY_Z = (.7361, .7372)                                # a veneer: bench feet, battery and body bolts keep their seats
LINING_TOP = 1.338
# +X / -X lining panels as (y0, y1); the -X side leaves the cargo doorway (-.345 .. .590) open
PANELS = {1: [(-.630, -.335), (-.323, .575), (.590, 1.505), (1.518, 1.925)],
          -1: [(-.630, -.375), (.612, 1.505), (1.518, 1.925)]}
TUB_Y, TUB_TOP, TUB_R = (.697, 1.603), .862, .13      # rear wheel tubs (phase0a/a2_shell.tub)
# One cover over gearbox and transfer case, from under the doghouse through the partition, as (y, top, half width).
# The transfer case (z .814 up to y -.107) and the floor hole (to y -.06) set how far back it reaches; the flat top
# at .942 carries the table's stanchion and stays under the folded table.
TUNNEL = ((-.752, .942, .255), (-.640, .942, .255), (-.400, .942, .255), (-.330, .939, .255), (-.250, .925, .253),
          (-.170, .901, .250), (-.100, .869, .244), (-.055, .838, .234), (-.040, .805, .216))
TUNNEL_Z, TUNNEL_R = .738, .07
TUNNEL_BOX = (Vector((-.256, -.753, .7375)), Vector((.256, -.039, .943)))     # holds the 0A covers, nothing else
# inner face of the cab door flange beside the ammeter, and the way into the flange
RELIEF = ((.7804, -1.6018, 1.3559), (.7684, -1.6240, 1.3621), (.8245, -1.6407, 1.2716), (.8140, -1.6642, 1.2752))
RELIEF_D = Vector((.79, -.28, .54)).normalized() * .004


# ------------------------------------------------------------------ helpers
def closed(m, front, back, tris, mat, top_mat=None):
    """Closed solid between two layers of points that share one triangulation; faces outwards."""
    n0 = len(m.f)
    a = [m.vert(p) for p in front]
    b = [m.vert(p) for p in back]
    edges = set()
    for t in tris:
        m.face([a[i] for i in t], top_mat or mat)
        m.face([b[i] for i in t[::-1]], mat)
        edges |= {(t[i], t[(i + 1) % 3]) for i in range(3)}
    for i, j in edges:
        if (j, i) not in edges:
            m.face([a[j], a[i], b[i], b[j]], mat)
    orient(m, n0)


def orient(m, n0):
    """Turn the faces from index n0 on so that they enclose a positive volume."""
    c = m.v[m.f[n0][0]]
    vol = sum((m.v[f[0]] - c).dot((m.v[f[i]] - c).cross(m.v[f[i + 1]] - c)) for f in m.f[n0:] for i in range(1, len(f) - 1))
    if vol < 0:
        for i in range(n0, len(m.f)):
            m.f[i] = m.f[i][::-1]
            m.uv[i] = m.uv[i][::-1]


def prism(m, loop, to3d, d0, d1, mat, top_mat=None, pts=()):
    """Extrude the closed 2D `loop` from depth d0 to d1; top_mat goes on the d1 face."""
    P, T = triangulate(loop, (), pts, .004)
    closed(m, [to3d(p.x, p.y, d1) for p in P], [to3d(p.x, p.y, d0) for p in P], T, mat, top_mat)


def bar(m, sections, mat):
    """Closed bar through 4-point cross sections."""
    n0 = len(m.f)
    ix = [[m.vert(p) for p in s] for s in sections]
    for a, b in zip(ix, ix[1:]):
        for j in range(4):
            m.face([a[j], a[(j + 1) % 4], b[(j + 1) % 4], b[j]], mat)
    m.face(ix[0][::-1], mat)
    m.face(ix[-1], mat)
    orient(m, n0)


def arch(y0, y1, z0, z1, r, n=5):
    """Same outline as the shell's wheel tubs and tunnel cover: up, round, across, round, down."""
    p = [(y0, z0)]
    p += [(y0 + r - r * math.cos(math.pi / 2 * i / n), z1 - r + r * math.sin(math.pi / 2 * i / n)) for i in range(n + 1)]
    p += [(y1 - r + r * math.sin(math.pi / 2 * i / n), z1 - r + r * math.cos(math.pi / 2 * i / n)) for i in range(n + 1)]
    return p + [(y1, z0)]


def merge(obj, m):
    """Append the solids of `m` (world space) to `obj` without touching its vertices, faces or corner normals."""
    tmp = bpy.data.objects.new('b3_tmp', bpy.data.meshes.new('b3_tmp'))
    bpy.context.scene.collection.objects.link(tmp)
    m.write(tmp)
    me, add = obj.data, tmp.data
    add.transform(world(obj).inverted())
    mats = [x.name for x in me.materials]
    names = [x.name for x in add.materials]
    mats += [n for n in names if n not in mats]
    idx = [mats.index(names[p.material_index]) for p in add.polygons]
    n0 = len(me.polygons)
    bm = bmesh.new()
    bm.from_mesh(me)
    bm.from_mesh(add)
    bm.to_mesh(me)
    bm.free()
    for n in mats[len(me.materials):]:
        me.materials.append(bpy.data.materials[n])
    for p, i in zip(me.polygons[n0:], idx):
        p.material_index = i
    me.update()
    bpy.data.objects.remove(tmp)
    bpy.data.meshes.remove(add)


def plywood_material():
    if PLY not in bpy.data.materials:
        mat = bpy.data.materials['MAT_Body_Hardboard'].copy()
        mat.name = PLY
        b = next(n for n in mat.node_tree.nodes if n.type == 'BSDF_PRINCIPLED')
        b.inputs['Base Color'].default_value = (.27, .165, .07, 1)
        b.inputs['Roughness'].default_value = .72
        mat.diffuse_color = (.27, .165, .07, 1)


# ------------------------------------------------------------------ changes to the 0A shell
def cover_faces(me):
    """Polygon indices of the two 0A tunnel covers: the whole pieces of the shell that lie inside TUNNEL_BOX."""
    root = list(range(len(me.vertices)))

    def find(a):
        while root[a] != a:
            root[a] = root[root[a]]
            a = root[a]
        return a
    for e in me.edges:
        root[find(e.vertices[0])] = find(e.vertices[1])
    lo, hi = TUNNEL_BOX
    out = {find(v.index) for v in me.vertices if not all(lo[k] <= v.co[k] <= hi[k] for k in range(3))}
    return {p.index for p in me.polygons if find(p.vertices[0]) not in out}


def relieve(me):
    """Move the RELIEF verts 4 mm into the flange; returns their indices."""
    ix = []
    for p in RELIEF:
        v = min(me.vertices, key=lambda v: (v.co - Vector(p)).length)
        assert (v.co - Vector(p)).length < .0005, ('flange vert gone', p)
        v.co += RELIEF_D
        ix.append(v.index)
    me.update()
    return ix


def drop_covers(o):
    gone = cover_faces(o.data)
    assert gone, 'no 0A tunnel covers'
    bm = bmesh.new()
    bm.from_mesh(o.data)
    bm.faces.ensure_lookup_table()
    bmesh.ops.delete(bm, geom=[bm.faces[i] for i in sorted(gone)], context='FACES')
    bm.to_mesh(o.data)
    bm.free()
    o.data.update()


def stud(m, base, tip):
    """Four-sided dome head: a press stud or a flange screw."""
    n0 = len(m.f)
    i = [m.vert(p) for p in base]
    top = m.vert(tip)
    for k in range(4):
        m.face([i[k], i[(k + 1) % 4], top], CHR)
    m.face([i[3], i[2], i[1], i[0]], CHR)
    orient(m, n0)


def tunnel(m):
    """The one engine-tunnel cover (photos 07 and 10): rounded across, its back curving down to the floor, with a
    flange screwed to the floor and a seam flange on the partition."""
    z0 = TUNNEL_Z
    outline = lambda top, w: arch(-w, w, z0, top, min(TUNNEL_R, .8 * (top - z0)))
    rows = [(y, outline(top, w)) for y, top, w in TUNNEL]
    k = len(rows[0][1])
    V = [(x, y, z) for y, p in rows for x, z in p]
    F_ = [(i * k + j, i * k + j + 1, (i + 1) * k + j + 1, (i + 1) * k + j) for i in range(len(rows) - 1) for j in range(k - 1)]
    y1, end = rows[-1]
    P, T = triangulate(end, (), (), .004)
    b = len(V)
    V += [(p.x, y1, p.y) for p in P]
    F_ += [tuple(b + i for i in t) for t in T]
    sheet(m, V, F_, .006, K, (0, -.40, .75))
    # floor flange along both sides and round the back
    path = [Vector((w, y)) for y, _, w in (TUNNEL[2], TUNNEL[4], TUNNEL[6], TUNNEL[7], TUNNEL[8])]
    path = [Vector((TUNNEL[1][2], PART_Y1 - .001)), *path]
    path += [Vector((-p.x, p.y)) for p in path[::-1]]
    z, sec = PLY_Z[1], []
    for i, p in enumerate(path):
        t = (path[min(i + 1, len(path) - 1)] - path[max(i - 1, 0)]).normalized()
        n = Vector((t.y, -t.x))
        if n.dot(p - Vector((0, -.40))) < 0:      # outwards
            n = -n
        a, c = p - n * .004, p + n * .018
        sec.append([Vector((a.x, a.y, z)), Vector((c.x, c.y, z)), Vector((c.x, c.y, z + .005)), Vector((a.x, a.y, z + .006))])
    bar(m, sec, K)
    # its screws
    heads = [(sg * (TUNNEL[1][2] + .010), y) for sg in (1, -1) for y in (-.56, -.36, -.17)] + [(-.12, -.030), (.12, -.030)]
    for x, y in heads:
        stud(m, [Vector((x + a, y + b, z + .0045)) for a, b in ((.006, 0), (0, .006), (-.006, 0), (0, -.006))],
             Vector((x, y, z + .009)))
    # seam flange on the partition; it stays 7 mm clear of the folded table
    _, top, w = TUNNEL[1]
    p = [Vector(q) for q in outline(top, w)]
    sec = []
    for i, q in enumerate(p):
        t = (p[min(i + 1, len(p) - 1)] - p[max(i - 1, 0)]).normalized()
        n = Vector((-t.y, t.x))
        a, c = q - n * .003, q + n * .016
        a.y, c.y = max(a.y, z0), max(c.y, z0)
        sec.append([Vector((a.x, PART_Y1 - .001, a.y)), Vector((c.x, PART_Y1 - .001, c.y)),
                    Vector((c.x, PART_Y1 + .004, c.y)), Vector((a.x, PART_Y1 + .004, a.y))])
    bar(m, sec, K)


# ------------------------------------------------------------------ body shell additions
class Walls:
    """Inner surface of the untouched shell."""

    def __init__(self):
        o = O['Part_Body_MainShell']
        me = o.data
        from mathutils.bvhtree import BVHTree
        self.t = BVHTree.FromPolygons([v.co.copy() for v in me.vertices], [p.vertices[:] for p in me.polygons])

    def x(self, sg, y, z):
        """|x| of the side wall. Over a wheel tub the ray would hit the tub: the wall there is the same as at y .65."""
        if .66 < y < 1.64 and z < .90:
            y = .65
        hit = self.t.ray_cast(Vector((sg * .30, y, z)), Vector((sg, 0, 0)), .8)[0]
        assert hit is not None, ('no wall', sg, y, z)
        return abs(hit.x)

    def roof(self, x, y):
        return self.t.ray_cast(Vector((x, y, 1.70)), Vector((0, 0, 1)), .6)[0].z


def partition(m, w):
    xw = lambda sg, z: sg * (w.x(sg, -.648, max(z, .75)) + .004)
    zs = [.80, .90, 1.00, 1.10, 1.20, 1.24, 1.275, PART_Z1]
    # notches: tunnel cover (arch +-.255, top .942) and battery (x .436 .. .724, top .988)
    tunnel = [(x, z) for x, z in arch(-.254, .254, .7355, .941, .069)]
    loop = [(xw(-1, .736), .7355), *tunnel, (.428, .7355), (.428, 1.008), (.732, 1.008), (.732, .7355), (xw(1, .736), .7355)]
    loop += [(xw(1, z), z) for z in zs] + [(xw(-1, z), z) for z in zs[::-1]]
    prism(m, loop, lambda x, z, d: Vector((x, d, z)), PART_Y0, PART_Y1, K)
    # black capping rail along the top edge
    a, b = xw(-1, 1.31), xw(1, 1.31)
    m.box((a, PART_Y0 - .003, PART_Z1 - .006), (b, PART_Y1 + .004, PART_Z1 + .012), BLK)
    # pressed stiffeners on the rear face
    for x0, x1, z in ((-.86, -.36, .86), (-.86, -.36, 1.00), (-.86, -.36, 1.13), (.34, .86, 1.09), (.34, .86, 1.17)):
        m.box((x0, PART_Y1 - .001, z - .006), (x1, PART_Y1 + .004, z + .006), K)
    # hinge brackets of the folding table: gussets reaching back to the axis, its pivot bolts sit on them
    hy, hz = HINGE.y, HINGE.z
    plate = [(PART_Y1 - .001, hz - .090), (hy - .006, hz - .018), (hy + .012, hz - .014), (hy + .012, hz + .016),
             (PART_Y1 - .001, hz + .016)]
    for sg in (1, -1):
        a, b = sorted((sg * (TABLE_W + .001), sg * (TABLE_W + .007)))
        prism(m, plate, lambda y, z, d: Vector((d, y, z)), a, b, BLK)
    # stanchion on the tunnel cover: a post with a fork that takes the foot of the table leg
    y = PIVOT.y
    low = TUNNEL[2][1] - .002
    split = LEG_END - .045                  # the foot dips about 30 mm on its way out of the fork
    m.box((-.030, y - .022, low), (.030, y + .022, low + .010), BLK, bevel=.0015)
    m.box((-.0145, y - .009, low + .008), (.0145, y + .009, split), BLK)
    for a, b in ((-.0145, -.0105), (.0105, .0145)):
        m.box((a, y - .007, split - .002), (b, y + .007, LEG_END + .010), BLK)


def lining(m, w):
    """Black vinyl panels under the windows; over the rear wheel tubs their lower edge follows the arch."""
    tub = arch(TUB_Y[0] - .006, TUB_Y[1] + .006, .565, TUB_TOP + .007, TUB_R + .006, 4)
    for sg, panels in PANELS.items():
        for y0, y1 in panels:
            low = PLY_Z[1] + .0012
            curve = [(y, z) for y, z in tub if y0 + .004 < y < y1 - .004 and z > low + .004]
            bottom = [(y0, low)]
            if curve:
                first, last = tub[1], tub[-2]
                if y0 < first[0] - .004:
                    bottom += [(first[0] - .002, low)]
                bottom += curve
                if y1 > last[0] + .004:
                    bottom += [(last[0] + .002, low)]
            bottom += [(y1, low)]
            n = max(1, math.ceil((y1 - y0) / (.14 if y1 > 1.6 else .50)))
            ys = [y0 + (y1 - y0) * i / n for i in range(n + 1)]
            zs = [.95, 1.16, 1.235, 1.29]
            loop = bottom + [(y1, z) for z in zs if z > low + .02]
            loop += [(y, LINING_TOP) for y in ys[::-1]] + [(y0, z) for z in zs[::-1] if z > low + .02]
            pts = [(y, z) for y in ys[1:-1] for z in zs if not (TUB_Y[0] - .02 < y < TUB_Y[1] + .02 and z < .92)]
            P, T = triangulate(loop, (), pts, .012)
            wall = [w.x(sg, p.x, p.y) for p in P]
            closed(m, [Vector((sg * (x - .007), p.x, p.y)) for p, x in zip(P, wall)],
                   [Vector((sg * (x + .002), p.x, p.y)) for p, x in zip(P, wall)], T, VINYL)
            # press studs, as on the photo
            for y in (y0 + .035, y1 - .035):
                z, r = 1.30, .007
                x = w.x(sg, y, z) - .0069
                stud(m, [Vector((sg * x, y + a, z + b)) for a, b in ((r, 0), (0, r), (-r, 0), (0, -r))],
                     Vector((sg * (x - .005), y, z)))


def trim(m, w):
    """Window pillar covers, the strip along the cant rail and two more headliner bows."""
    for sg, yc, h in ((1, -.331, .024), (1, .592, .026), (1, 1.513, .028), (-1, .611, .016), (-1, 1.513, .028)):
        sec = []
        for z in (1.343, 1.45, 1.57, 1.69, 1.797):
            x = w.x(sg, yc, z)
            sec.append([Vector((sg * (x + .002), yc - h, z)), Vector((sg * (x - .006), yc - h + .005, z)),
                        Vector((sg * (x - .006), yc + h - .005, z)), Vector((sg * (x + .002), yc + h, z))])
        bar(m, sec, K)
    for sg, ys in ((1, (-.632, .0, .60, 1.20, 1.55, 1.70, 1.79, 1.86)), (-1, (-.632, -.374)),
                   (-1, (.612, 1.20, 1.55, 1.70, 1.79, 1.86))):
        sec = []
        for y in ys:
            a, b = w.x(sg, y, 1.804), w.x(sg, y, 1.832)
            sec.append([Vector((sg * (a + .002), y, 1.804)), Vector((sg * (a - .006), y, 1.804)),
                        Vector((sg * (b - .006), y, 1.832)), Vector((sg * (b + .002), y, 1.832))])
        bar(m, sec, BLK)
    # arched bows between the three the shell already has
    for y in (.44, 1.555):
        xs = [-.80 + 1.6 * i / 12 for i in range(13)]
        p = [Vector((x * .985, y, w.roof(x * .985, y) - .006)) for x in xs]
        sec = []
        for i in range(13):
            t = (p[min(i + 1, 12)] - p[max(i - 1, 0)]).normalized()
            up = Vector((-t.z, 0, t.x))
            sec.append([p[i] + Vector((0, a, 0)) + up * b for a, b in ((-.018, -.012), (.018, -.012), (.018, .012), (-.018, .012))])
        bar(m, sec, GREY)


def floor(m, w):
    """Plywood sheet on the cargo floor, its cut lines, and the slot left open at the rear sill.

    The cab steps (x .86, y -1.70) were already closed out to the sill line by 0A, so nothing is added there."""
    xw = lambda sg, y: sg * (w.x(sg, y, .75) + .002)
    z0, z1 = PLY_Z
    # front edge and the notch around the tunnel cover, 2 mm under its walls
    t = [(.253, -.641)] + [(wd - .002, min(y, -.042)) for y, _, wd in TUNNEL if y > -.6]
    loop = [(xw(-1, -.63), -.641)] + [(-x, y) for x, y in t] + t[::-1] + [(xw(1, -.63), -.641)]
    # the wheel tubs stand .002 into the notches
    tub = [(.505, .699), (.475, .712), (.462, .744), (.462, 1.556), (.475, 1.588), (.505, 1.601)]
    side = [(xw(1, .69), .699), *tub, (xw(1, 1.61), 1.601)]
    loop += [(xw(1, 0), .0)] + side + [(xw(1, y), y) for y in (1.72, 1.84)] + [(xw(1, 1.93), 1.955)]
    loop += [(xw(-1, 1.93), 1.955)] + [(xw(-1, y), y) for y in (1.84, 1.72)] + [(-x, y) for x, y in side[::-1]]
    loop += [(-.934, .606), (-.881, .588), (-.881, -.343), (-.934, -.362)]     # doorway edge of the floor
    prism(m, loop, lambda x, y, d: Vector((x, y, d)), z0, z1, PLY)
    # cut lines between the sheets
    lines = [(-.002, -.038, .002, .457), (-.002, .463, .002, 1.247), (-.002, 1.253, .002, 1.953),
             (-.877, .458, .930, .462), (-.458, 1.248, -.003, 1.252), (.003, 1.248, .458, 1.252)]
    for a, b, c, d in lines:
        m.box((a, b, z1 - .0003), (c, d, z1 + .0008), BLK)
    # threshold between the floor and the rear door flange (the leaves start at z .730)
    end = lambda x: S(s_of_x(x, .73, True), .73).y - .020
    xs = (.79, .72, .60, .45, .25, 0)
    loop = [(-.79, 1.945), (.79, 1.945)] + [(x, end(x)) for x in xs] + [(-x, end(x)) for x in xs[-2::-1]]
    prism(m, loop, lambda x, y, d: Vector((x, y, d)), .718, .7274, K)


def hole_centre():
    """Where the column goes through the floor, from the steering step's own axis (the boot leans a little back)."""
    from b4_steer import INPUT_TOP, INPUT_AXIS
    p = INPUT_TOP + INPUT_AXIS * ((PLY_Z[0] - INPUT_TOP.z) / INPUT_AXIS.z)
    return Vector((p.x, p.y + .0016))


def circle(c, r, n=16):
    return [c + Vector((math.cos(2 * math.pi * i / n), math.sin(2 * math.pi * i / n))) * r for i in range(n)]


def grommet(m, c):
    n0 = len(m.f)
    z = PLY_Z[0] - .0002
    prof = [None, (RING_R, 0), (RING_R, .006), (RING_R - .002, .0098), (HOLE_R + .001, .0098),
            (HOLE_R - .001, .0065), (HOLE_R - .001, .001), (SEAL_R, .001), (SEAL_R, 0)]     # thin seal under the boot
    prof[0] = (SEAL_R, 0)
    m.revolve(prof, BLK, Matrix.Translation((c.x, c.y, z)), 16)
    orient(m, n0)


def floor_hole(o, c):
    """Cut a round hole through both faces of the floor plate and close it with a sleeve."""
    from mathutils.geometry import closest_point_on_tri
    bm = bmesh.new()
    bm.from_mesh(o.data)
    uvl = bm.loops.layers.uv.active
    ring = circle(c, HOLE_R)
    rims = []
    for z, up in ((.7360, True), (.7150, False)):
        def near(f):
            if not all(abs(v.co.z - z) < .002 for v in f.verts):
                return False
            p = Vector((c.x, c.y, z))
            v = [q.co for q in f.verts]
            return any((closest_point_on_tri(p, v[0], v[i], v[i + 1]) - p).length < HOLE_R + .004 for i in range(1, len(v) - 1))
        sel = [f for f in bm.faces if near(f)]
        assert sel, ('no floor faces at', z)
        chosen = set(sel)
        step = {}
        for f in sel:
            for lp in f.loops:
                if sum(g in chosen for g in lp.edge.link_faces) == 1:
                    a, b = lp.vert, lp.link_loop_next.vert
                    if not up:          # order the outline anticlockwise seen from above
                        a, b = b, a
                    assert a not in step, 'floor outline touches itself'
                    step[a] = b
        loop = [next(iter(step))]
        while step[loop[-1]] != loop[0]:
            loop.append(step[loop[-1]])
        assert len(loop) == len(step), 'floor outline is not one loop'
        inner = {v for f in sel for v in f.verts} - set(loop)
        big = max(sel, key=lambda f: f.calc_area())
        a, b, d = [lp for lp in big.loops][:3]
        mat = big.material_index
        e1, e2 = b.vert.co.xy - a.vert.co.xy, d.vert.co.xy - a.vert.co.xy
        u0, u1, u2 = a[uvl].uv.copy(), b[uvl].uv - a[uvl].uv, d[uvl].uv - a[uvl].uv
        inv = Matrix(((e1.x, e2.x), (e1.y, e2.y))).inverted()

        def uv_at(p):
            k = inv @ (p - a.vert.co.xy)
            return u0 + u1 * k.x + u2 * k.y
        old = {(round(v.co.x, 6), round(v.co.y, 6)): v for v in loop}
        P, T = triangulate([v.co.xy.copy() for v in loop], (ring,), [v.co.xy.copy() for v in inner], .004)
        uvs = [uv_at(p) for p in P]
        bmesh.ops.delete(bm, geom=sel, context='FACES')
        verts = []
        for p in P:
            v = old.get((round(p.x, 6), round(p.y, 6)))
            verts.append(v if v is not None else bm.verts.new((p.x, p.y, z)))
        for t in T:
            t = t if up else t[::-1]
            f = bm.faces.new([verts[i] for i in t])
            f.material_index = mat
            for lp, i in zip(f.loops, t):
                lp[uvl].uv = uvs[i]
        rim = []
        for q in ring:
            i = min(range(len(P)), key=lambda i: (P[i] - q).length)
            assert (P[i] - q).length < 1e-5, 'hole outline lost'
            rim.append(verts[i])
        rims.append(rim)
    top, bot = rims
    slot = o.data.materials.find(K)
    for i in range(len(top)):
        j = (i + 1) % len(top)
        f = bm.faces.new((top[i], top[j], bot[j], bot[i]))
        f.material_index = slot
        for lp, q in zip(f.loops, ((i, 1), (i + 1, 1), (i + 1, 0), (i, 0))):
            lp[uvl].uv = (q[0] * .015, q[1] * .021)
    bm.to_mesh(o.data)
    bm.free()
    o.data.update()


def cut(o, cutter):
    """Exact boolean difference, shell by shell, of the closed world-space bmesh `cutter` from the closed shells of `o`."""
    cutter.transform(world(o).inverted())
    bmesh.ops.recalc_face_normals(cutter, faces=cutter.faces)
    lo = [min(v.co[k] for v in cutter.verts) for k in range(3)]
    hi = [max(v.co[k] for v in cutter.verts) for k in range(3)]
    uv = cutter.loops.layers.uv.new('UVMap')
    for f in cutter.faces:
        f.normal_update()
        k = max(range(3), key=lambda i: abs(f.normal[i]))
        i, j = [a for a in range(3) if a != k]
        for lp in f.loops:
            lp[uv].uv = (lp.vert.co[i], lp.vert.co[j])
    bm = bmesh.new()
    bm.from_mesh(o.data)
    seen, hit = set(), []
    for f0 in bm.faces:
        if f0 in seen:
            continue
        stack, sh = [f0], []
        seen.add(f0)
        while stack:
            f = stack.pop()
            sh.append(f)
            for e in f.edges:
                for g in e.link_faces:
                    if g not in seen:
                        seen.add(g)
                        stack.append(g)
        p = [v.co for f in sh for v in f.verts]
        if all(min(q[k] for q in p) < hi[k] - 1e-6 and max(q[k] for q in p) > lo[k] + 1e-6 for k in range(3)):
            hit.append(sh)
    results = []
    for sh in hit:
        part = bm.copy()
        part.faces.ensure_lookup_table()
        bm.faces.index_update()
        keep = {f.index for f in sh}
        part.faces.index_update()
        bmesh.ops.delete(part, geom=[f for f in part.faces if f.index not in keep], context='FACES')
        objs = []
        for tag, src in (('part', part), ('cutter', cutter)):
            me = bpy.data.meshes.new('b3_' + tag)
            src.to_mesh(me)
            for mat in o.data.materials:
                me.materials.append(mat)
            t = bpy.data.objects.new('b3_' + tag, me)
            bpy.context.scene.collection.objects.link(t)
            objs.append(t)
        part.free()
        a, b = objs
        b.data.polygons.foreach_set('material_index', [sh[0].material_index] * len(b.data.polygons))
        mod = a.modifiers.new('cut', 'BOOLEAN')
        mod.operation, mod.solver, mod.object = 'DIFFERENCE', 'EXACT', b
        results.append(bpy.data.meshes.new_from_object(a.evaluated_get(bpy.context.evaluated_depsgraph_get())))
        for t in objs:
            me = t.data
            bpy.data.objects.remove(t)
            bpy.data.meshes.remove(me)
    bmesh.ops.delete(bm, geom=[f for sh in hit for f in sh], context='FACES')
    for me in results:
        bm.from_mesh(me)
        bpy.data.meshes.remove(me)
    bmesh.ops.triangulate(bm, faces=[f for f in bm.faces if len(f.verts) > 4])
    for e in bm.edges:
        e.smooth = len(e.link_faces) == 2 and e.calc_face_angle(0) <= math.radians(35)
    bm.to_mesh(o.data)
    bm.free()
    cutter.free()
    o.data.update()


def block(lo, hi):
    bm = bmesh.new()
    bmesh.ops.create_cube(bm, size=1)
    for v in bm.verts:
        v.co = [(lo[k] + hi[k]) / 2 + v.co[k] * (hi[k] - lo[k]) for k in range(3)]
    return bm


def floor_mat():
    """Round notch in the right mat, around the grommet."""
    c = hole_centre()
    bm = bmesh.new()
    bmesh.ops.create_cone(bm, cap_ends=True, segments=16, radius1=RING_R - .001, radius2=RING_R - .001, depth=.06)
    bm.transform(Matrix.Translation((c.x, c.y, .745)))
    cut(O['Part_Body_FloorMat_R'], bm)


def shroud():
    """Recess in the shroud top for the open glovebox lid, a nick for the lifted doghouse, shorter ribs, and the
    +X floor lug with its doghouse screw moved forward, out of the way of the steering input hole."""
    o = O['Part_Body_RadiatorShroud']
    M = world(o)
    inv = M.inverted()
    bm = bmesh.new()
    bm.from_mesh(o.data)
    for v in bm.verts:                  # the three ribs on top now start at x -.24
        p = M @ v.co
        if p.z > 1.1675 and p.x < -.355 and -1.66 < p.y < -1.46:
            v.co = inv @ (p + Vector((.125, 0, 0)))
    for v in bm.verts:
        p = M @ v.co
        if p.x > .4095 and -1.714 < p.y < -1.686 and p.z < .742:
            v.co = inv @ (p + Vector((0, LUG_DY, 0)))
    bm.to_mesh(o.data)
    bm.free()
    so = O['Socket_Bolt_M6_Doghouse_06']
    S6 = world(so).copy()
    if S6.translation.y > -1.72:
        S6.translation.y += LUG_DY
        so.matrix_parent_inverse, so.matrix_basis = Matrix(), M.inverted() @ S6
        bpy.context.view_layer.update()
    cut(o, block((-.46, -1.737, 1.1375), (-.250, -1.595, 1.25)))
    # the alternator boss of the doghouse starts 34 mm ahead of the lid and passes the edge of this top on the way up
    cut(o, block((.2995, -1.466, 1.150), (.3120, -1.40, 1.25)))
    # floor and two upstands of the recess
    m = Mesh()
    for lo, hi in (((-.4085, -1.737, 1.1335), (-.2485, -1.594, 1.1375)), ((-.2510, -1.736, 1.1370), (-.2470, -1.594, 1.160)),
                   ((-.4080, -1.5975, 1.1370), (-.2500, -1.5935, 1.160))):
        m.box(lo, hi, K)
    merge(o, m)


def shell():
    plywood_material()
    drop_covers(O['Part_Body_MainShell'])
    relieve(O['Part_Body_MainShell'].data)
    w, m = Walls(), Mesh()
    tunnel(m)
    partition(m, w)
    lining(m, w)
    trim(m, w)
    floor(m, w)
    grommet(m, hole_centre())
    floor_hole(O['Part_Body_MainShell'], hole_centre())     # before the merge: only the 0A floor is cut
    merge(O['Part_Body_MainShell'], m)


# ------------------------------------------------------------------ folding table
def table():
    o = new_part('Part_Body_FoldingTable', loc=HINGE)
    m = Mesh()
    r, n = .045, 4
    a, b = TABLE_W, TABLE_D
    loop = [(-a, -.008), (a, -.008)]     # y from the axis
    loop += [(a - r + r * math.cos(math.pi / 2 * i / n), b - r + r * math.sin(math.pi / 2 * i / n)) for i in range(n + 1)]
    loop += [(-a + r - r * math.sin(math.pi / 2 * i / n), b - r + r * math.cos(math.pi / 2 * i / n)) for i in range(n + 1)]
    z = HINGE.z + TABLE_E
    P, T = triangulate(loop, (), (), .004)
    at = lambda p, dz: Vector((p.x, HINGE.y + p.y, z + dz))
    closed(m, [at(p, TABLE_T) for p in P], [at(p, -TABLE_T) for p in P], T, BLK, GREY)
    # light laminate, a step inside the black edge
    lam = inset([Vector(p) for p in loop], .012)
    P, T = triangulate(lam, (), (), .004)
    closed(m, [at(p, TABLE_T + .0012) for p in P], [at(p, TABLE_T - .001) for p in P], T, GREY)
    # hinge ears down to the axis, 24 mm thick there so the pivot bolts end inside them; ears that carry the leg
    for sg in (1, -1):
        x0, x1 = sorted((sg * (a - .012), sg * a))
        m.box((x0, HINGE.y - .012, HINGE.z - .012), (x1, HINGE.y + .012, z - TABLE_T + .001), BLK)
        x0, x1 = sorted((sg * .025, sg * .029))
        m.box((x0, PIVOT.y - .009, PIVOT.z - .006), (x1, PIVOT.y + .009, z - TABLE_T + .001), BLK)
    m.write(o)
    leg = O.get('Leg_FoldingTable') or O.new('Leg_FoldingTable', bpy.data.meshes.new('Leg_FoldingTable'))
    for c in list(leg.users_collection):
        c.objects.unlink(leg)
    o.users_collection[0].objects.link(leg)
    leg.parent = None
    leg.matrix_world = Matrix.Translation(PIVOT)
    bpy.context.view_layer.update()
    m = Mesh()
    m.tube([(-.025, PIVOT.y, PIVOT.z), (.025, PIVOT.y, PIVOT.z)], .007, CHR, 8)
    m.tube([(0, PIVOT.y, PIVOT.z), (0, PIVOT.y, LEG_END + .003)], .008, CHR, 8)
    m.revolve([(0, 0), (.0095, 0), (.0095, .006), (0, .006)], BLK, Matrix.Translation((0, PIVOT.y, LEG_END)), 8)
    m.write(leg)
    leg.parent, leg.matrix_parent_inverse = o, Matrix()
    leg.matrix_basis = world(o).inverted() @ Matrix.Translation(PIVOT)
    bpy.context.view_layer.update()
    for side, sg in (('L', -1), ('R', 1)):   # L = -X, as on the rear benches
        add_socket(f'Bolt_M6_FoldTable_{side}', o.name, (sg * (TABLE_W + .0072), HINGE.y, HINGE.z), (sg, 0, 0), 'M6')
    collider('Col_Body_FoldingTable', o.name,
             box_points((-a, HINGE.y - .008, z - TABLE_T), (a, HINGE.y + b, z + TABLE_T)))


# ------------------------------------------------------------------ rear cabin lamp
def lamp():
    front = O['Part_Elec_CabinLamp']
    name = 'Part_Elec_CabinLamp_Rear'
    o = O.get(name)
    if o is None:
        o = O.new(name, front.data.copy())
        front.users_collection[0].objects.link(o)
    o.data.name = name
    F = world(front)
    M = Matrix.Translation((0, LAMP_Y - F.translation.y, 0)) @ F
    # seat the base plate on the headliner, its rim half a millimetre into it
    w = Walls()
    local = [v.co for v in o.data.vertices]
    top = max((M @ v).z for v in local)
    z = min(w.roof(x, y) for x in (-.068, 0, .068) for y in (LAMP_Y - .065, LAMP_Y, LAMP_Y + .065))
    o.matrix_world = Matrix.Translation((0, 0, z + .0005 - top)) @ M
    bpy.context.view_layer.update()
    # its screw goes into the headliner right beside the rim, where the wrench can reach it
    add_socket('Bolt_M6_CabinLampRear', name, (.0782, LAMP_Y, w.roof(.0782, LAMP_Y) - .0001), (0, 0, -1), 'M6')
    collider('Col_Elec_CabinLamp_Rear', name, [o.matrix_world @ v.co for v in o.data.vertices])


# ------------------------------------------------------------------ engine doghouse (phase0a/a7_chassis.doghouse + bulges)
ZF = .7365
X0, X1, Y0, Y1, YF, RC = -.409, .300, -1.452, -.680, -1.4185, .0335


def shells(o):
    """Connected pieces of a mesh in world space: (points, faces, material names, uvs)."""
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
    grp = {}
    for p in me.polygons:
        grp.setdefault(find(p.vertices[0]), []).append(p)
    uvl = me.uv_layers.active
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
            uv.append([tuple(uvl.data[l].uv) for l in p.loop_indices])
        out.append((v, f, mt, uv))
    return out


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
        k = min(v.normal.dot(f.normal) for f in v.link_faces)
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


def bounds(z):
    t = max(0, (z - ZF) / (1.35 - ZF))
    u = max(0, (z - 1.174) / .176)
    return X0 + .010 * u, X1 - .028 * u, Y0 + .047 * u, Y1 - .060 * t


def doghouse():
    o = O['Part_Body_EngineDoghouse']
    keep = [s for s in shells(o) if s[2][0] in (FLOOR, CHR)]      # top pad and handle; the rest is rebuilt
    m = Mesh()
    for v, f, mt, uv in keep:
        ix = [m.vert(p) for p in v]
        for face, mat, u in zip(f, mt, uv):
            m.face([ix[i] for i in face], mat, u)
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
    ic = next(i for i, p in enumerate(q) if abs(p.x - X0) < 1e-6 and p.y < -1)
    ir = next(i for i, p in enumerate(q) if abs(p.y - Y1) < 1e-6)

    def P(s, z):
        i = min(n - 1, max(0, bisect.bisect_right(S_, s) - 1))
        p = q[i].lerp(q[(i + 1) % n], (s - S_[i]) / (S_[i + 1] - S_[i]))
        x0, x1, y0, y1 = bounds(z)
        return Vector((x0 + (p.x - X0) / (X1 - X0) * (x1 - x0), y0 + (p.y - Y0) / (Y1 - Y0) * (y1 - y0), z))

    def s_side(y, z):
        _, _, y0, y1 = bounds(z)
        return Y0 + (y - y0) / (y1 - y0) * (Y1 - Y0) - YF

    def s_rear(x, z):
        x0, x1, _, _ = bounds(z)
        return S_[ir] + (q[ir].x - (X0 + (x - x0) / (x1 - x0) * (X1 - X0)))
    # notch for the oil filter pocket: outer skin x .350 from y -1.04 to -.86, z up to .87. The lid lifts .40 straight
    # past the knob of the 4WD lever, which ends at y -1.054: the pocket starts at -1.048
    B0, B1, BZ = -1.044, -.856, .906
    notch = ((B0, ZF), (B0, BZ), (B1, BZ), (B1, ZF))
    loop = [(0, ZF)] + [(s_side(y, z), z) for y, z in notch]
    loop += [(S_[i], ZF) for i in range(1, ir + 1)]
    ax, az, ar = .259, .946, .074
    tun = [(ax, ZF), (ax, .80)] + [(ax - ar + ar * math.cos(math.radians(15 * i)), az - ar + ar * math.sin(math.radians(15 * i))) for i in range(7)]
    tun += [(-x, z) for x, z in tun[::-1]]
    loop += [(s_rear(x, z), z) for x, z in tun]
    loop += [(S_[i], ZF) for i in range(ir + 1, ic + 1)]
    zl = 1.174
    loop += [(S_[i], zl) for i in range(ic, n + 1)] + [(L, 1.26)]
    loop += [(S_[i], 1.35) for i in range(n, -1, -1)] + [(0, 1.26), (0, zl)]
    pts = [(S_[i], z) for i in range(n + 1) for z in (1.174, 1.26)]
    pts += [(S_[i], z) for i in [*range(0, ir + 1), *range(ir + 1, ic + 1)] for z in (.80, .86, .95) if i]
    Q, T = triangulate(loop, (), pts, .006)
    V = [P(p.x, p.y) for p in Q]
    F_ = [tuple(t) for t in T]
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
    up = Vector((0, 0, 1))

    def band(path):
        path = [Vector((*p, ZF)) for p in path]
        fr = []
        for i in range(len(path)):
            t = (path[min(i + 1, len(path) - 1)] - path[max(i - 1, 0)]).normalized()
            fr.append((Vector((t.y, -t.x, 0)), up))
        m.sweep(path, fr, [(-.002, 0), (.004, 0), (.004, .015), (.002, .018), (-.002, .018)], K, closed=False)
    band([(X1, YF), (X1, -1.049)])
    band([(X1, -.851)] + [tuple(p) for p in q[1:ir + 1]] + [(ax + .001, Y1)])
    band([(-ax - .001, Y1)] + [tuple(p) for p in q[ir + 1:ic + 1]])
    pa = [Vector((x, bounds(z)[3] - .002, z)) for x, z in tun]
    fr = []
    for i in range(len(pa)):
        t = pa[min(i + 1, len(pa) - 1)] - pa[max(i - 1, 0)]
        fr.append((Vector((-t.z, 0, t.x)).normalized(), Vector((0, 1, 0))))
    m.sweep(pa, fr, [(-.004, -.006), (.0034, -.006), (.0034, .005), (-.004, .005)], BLK, closed=False)
    # pocket over the oil filter
    prof = lambda d: [(.350 - d, ZF), (.350 - d, .800), (.350 - d, .840), (.350 - d, .870 - d), (.3475 - d, .878 - d),
                      (.341 - d, .884 - d), (.2985, .912 - d)]
    rows = [(-1.048, .009), (-1.0455, .003), (-1.040, 0), (-.860, 0), (-.8545, .003), (-.852, .009)]
    k = len(prof(0))
    V, F_ = [], []
    for y, d in rows:
        V += [(x, y, z) for x, z in prof(d)]
    F_ += [(k * i + j, k * i + j + 1, k * i + j + k + 1, k * i + j + k) for i in range(5) for j in range(k - 1)]
    for y, d in (rows[0], rows[-1]):
        C, T = triangulate([(.2985, ZF)] + prof(d), (), (), .005)
        b = len(V)
        V += [(p.x, y, p.y) for p in C]
        F_ += [tuple(b + i for i in t) for t in T]
    sheet(m, V, F_, .0035, K, (.31, -.94, .77))
    # pressed boss beside the alternator: outer face x .306 over y -1.45 .. -1.24, z .82 .. .93.
    # Forward of the lid's front edge (y -1.4185) it lies over the fixed shroud wall, clear of it.
    a = [Vector((.3062, y, z)) for y, z in ((-1.450, .819), (-1.240, .819), (-1.240, .931), (-1.450, .931))]
    b = [Vector((.3002, y, z)) for y, z in ((-1.458, .811), (-1.232, .811), (-1.232, .939), (-1.458, .939))]
    closed(m, a, b, [(0, 1, 2), (0, 2, 3)], K)
    for (a, b), y in (((.2985, .323), -1.39), ((.2985, .323), -.76), ((-.432, -.4075), -1.39), ((-.432, -.4075), -.76)):
        m.box((a, y - .012, ZF), (b, y + .012, ZF + .004), K, bevel=.0015)
    m.write(o)


def run():
    shell()
    floor_mat()
    shroud()
    bpy.context.view_layer.update()
    table()
    lamp()
    doghouse()
    bpy.context.view_layer.update()
