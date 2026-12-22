"""Helpers shared by the Phase 0B steps: clean low-poly cab bolts, sockets and colliders."""
import math

import bmesh
import bpy
from mathutils import Matrix, Vector

from uaz_tools import world

UP = Vector((0, 0, 1))
# head across corners radius, head height, shank radius, shank length
BOLT = {'M6': (.0068, .0045, .0030, .010), 'M8': (.0088, .0058, .0040, .012),
        'M10': (.0112, .0072, .0050, .016), 'M12': (.0130, .0088, .0060, .020)}
WRENCH = {'M6': '10mm', 'M8': '13mm', 'M10': '17mm', 'M12': '19mm'}


def bolt_mesh(name, size, mat='MAT_UAZ_Steel_Zinc'):
    """New mesh datablock `name`: closed hex head on a closed round shank, 44 tris. Origin on the seat plane, +Z out.

    Every bolt object owns its mesh, named after it (tests/glb_contract_tests.rs)."""
    stale = bpy.data.meshes.get(name)
    if stale:
        stale.name = name + '_stale'
    r, h, rs, ln = BOLT[size]
    bm = bmesh.new()

    def prism(n, rad, z0, z1):
        ring = lambda z: [bm.verts.new((rad * math.cos(2 * math.pi * i / n), rad * math.sin(2 * math.pi * i / n), z)) for i in range(n)]
        a, b = ring(z0), ring(z1)
        for i in range(n):
            bm.faces.new((a[i], a[(i + 1) % n], b[(i + 1) % n], b[i]))
        for loop in (b, a[::-1]):
            for i in range(1, n - 1):
                bm.faces.new((loop[0], loop[i], loop[i + 1]))
    prism(6, r, 0, h)
    prism(6, rs, -ln, -.0002)
    bmesh.ops.triangulate(bm, faces=bm.faces)
    bm.normal_update()
    me = bpy.data.meshes.new(name)
    bm.to_mesh(me)
    bm.free()
    me.materials.append(bpy.data.materials[mat])
    me.uv_layers.new(name='UVMap')
    for p in me.polygons:
        for li in p.loop_indices:
            co = me.vertices[me.loops[li].vertex_index].co
            me.uv_layers['UVMap'].data[li].uv = (co.x / .03 + .5, co.y / .03 + .5)
    return me


def give_bolt_mesh(b, size, mat):
    """Replace the mesh of the bolt object `b` and drop the old one if nothing else uses it."""
    old = b.data
    b.data = bolt_mesh(b.name, size, mat)
    if old != b.data and not old.users:
        bpy.data.meshes.remove(old)


def frame(p, n):
    """Matrix at `p` with local Z along `n` and local Y as close to world up as it gets."""
    n = Vector(n).normalized()
    x = UP.cross(n)
    x = Vector((1, 0, 0)) if x.length < 1e-4 else x.normalized()
    M = Matrix((x, n.cross(x), n)).transposed().to_4x4()
    M.translation = Vector(p)
    return M


def _link_like(o, parent):
    for c in list(o.users_collection):
        c.objects.unlink(o)
    parent.users_collection[0].objects.link(o)


def add_socket(name, parent, p, axis, size, bolt=True):
    """`Socket_<name>` under the object `parent` (world pos `p`, outward `axis`), with its `<name>` bolt.

    Creates or moves; an existing bolt child keeps its name and gets the clean mesh."""
    par = bpy.data.objects[parent]
    s = bpy.data.objects.get('Socket_' + name) or bpy.data.objects.new('Socket_' + name, None)
    s.empty_display_size = .02
    _link_like(s, par)
    s.parent, s.matrix_parent_inverse = par, Matrix()
    s.matrix_basis = world(par).inverted() @ frame(p, axis)
    if bolt:
        b = bpy.data.objects.get(name)
        mat = b.data.materials[0].name if b and b.data.materials else 'MAT_UAZ_Steel_Zinc'
        if b is None:
            b = bpy.data.objects.new(name, bolt_mesh(name, size, mat))
        else:
            give_bolt_mesh(b, size, mat)
        _link_like(b, par)
        b.parent, b.matrix_parent_inverse, b.matrix_basis = s, Matrix(), Matrix()
    return s


def collider(name, parent, pts):
    """Convex hull of the world points `pts` as the `Col_` child of `parent`, identity local transform."""
    par = bpy.data.objects[parent]
    o = bpy.data.objects.get(name)
    if o is None:
        o = bpy.data.objects.new(name, bpy.data.meshes.new(name))
        bpy.data.collections['COL_Colliders'].objects.link(o)
        o.display_type, o.hide_render, o.hide_viewport = 'WIRE', True, True
    o.parent, o.matrix_parent_inverse, o.matrix_basis = par, Matrix(), Matrix()
    inv = world(par).inverted()
    bm = bmesh.new()
    for p in pts:
        bm.verts.new(inv @ Vector(p))
    r = bmesh.ops.convex_hull(bm, input=bm.verts)
    bmesh.ops.delete(bm, geom=list({g for g in r['geom_interior'] + r['geom_unused'] if isinstance(g, bmesh.types.BMVert)}), context='VERTS')
    bmesh.ops.dissolve_limit(bm, angle_limit=.001, verts=bm.verts, edges=bm.edges)
    bmesh.ops.triangulate(bm, faces=bm.faces)
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    me = bpy.data.meshes.new(name)
    bm.to_mesh(me)
    bm.free()
    old, o.data = o.data, me
    if old.users == 0:
        bpy.data.meshes.remove(old)
    me.name = name
    return o


def box_points(lo, hi, M=None):
    p = [Vector((x, y, z)) for x in (lo[0], hi[0]) for y in (lo[1], hi[1]) for z in (lo[2], hi[2])]
    return [M @ q for q in p] if M else p
