"""Phase 1.8 runner: bake the painted body and export module 04.

    blender -b assets/models/uaz452_master_pre1.blend --factory-startup -P scripts/blender/phase1/build.py -- \
        [--save assets/models/uaz452_master.blend] [--export DIR] [--textures DIR]

Re-runnable and deterministic: always start from the untouched pre1 backup.  Without --save the .blend is not
written; --export defaults to assets/models and --textures to assets/textures when --save is given."""
import os
import sys
import time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.dont_write_bytecode = True
sys.path[:0] = [HERE, os.path.dirname(HERE)]

import bmesh  # noqa: E402
import bpy  # noqa: E402
import numpy as np  # noqa: E402
from mathutils import Vector, kdtree  # noqa: E402
from mathutils.bvhtree import BVHTree  # noqa: E402
from PIL import Image  # noqa: E402

import paint  # noqa: E402
import unwrap as U  # noqa: E402
import uaz_tools as T  # noqa: E402

MAT = 'MAT_Body_KhakiGreen'
SIZE = 2048
COLL = '04_Body_Bukhanka'
# texel density per face class: outside, underside, cab interior, sealed inside other shells
DENSITY = (1.0, .7, .55, .22)
ALBEDO, ROUGHMETAL = 'uaz452_paint_albedo.png', 'uaz452_paint_mr.png'
T0 = time.time()


def log(*a):
    print('[paint %5.1fs]' % (time.time() - T0), *a, flush=True)


def paint_objects():
    mat = bpy.data.materials[MAT]
    objs = sorted((o for o in bpy.data.objects if o.type == 'MESH' and any(s.material == mat for s in o.material_slots)),
                  key=lambda o: o.name)
    outside = [o.name for o in objs if o.name not in bpy.data.collections[COLL].all_objects]
    if outside:
        raise RuntimeError('paint is used outside module 04: %s' % outside)
    return objs


def occluders():
    """One BVH of every visible surface of module 04, glass included."""
    verts, polys = [], []
    for o in sorted(bpy.data.collections[COLL].all_objects, key=lambda o: o.name):
        if o.type != 'MESH' or o.name.startswith('Col_'):
            continue
        w = T.world(o)
        base = len(verts)
        verts += [w @ v.co for v in o.data.vertices]
        polys += [[base + i for i in p.vertices] for p in o.data.polygons]
    return BVHTree.FromPolygons(verts, polys)


def hemisphere(n):
    """n cosine-weighted directions around +Z."""
    k = np.arange(n) + .5
    r = np.sqrt(k / n)
    a = k * 2.399963229728653
    return np.stack([r * np.cos(a), r * np.sin(a), np.sqrt(1 - r * r)], 1)


def rays(bvh, p, n, dirs, dist):
    """Share of rays from p (around normal n) that hit something within dist."""
    n = Vector(n)
    t = n.orthogonal().normalized()
    b = n.cross(t)
    o = Vector(p) + n * .0015
    hit = 0
    for d in dirs:
        if bvh.ray_cast(o, t * d[0] + b * d[1] + n * d[2], dist)[0] is not None:
            hit += 1
    return hit / len(dirs)


def collect_faces(objs, bvh):
    """Painted faces in world space, with a class for texel density."""
    faces = []
    dirs = [Vector(d) for d in hemisphere(24)]
    for o in objs:
        me = o.data
        slot = {i for i, s in enumerate(o.material_slots) if s.material and s.material.name == MAT}
        w = T.world(o)
        co = [w @ v.co for v in me.vertices]
        me.calc_loop_triangles()
        tris = {}
        for t in me.loop_triangles:
            tris.setdefault(t.polygon_index, []).append(tuple(t.loops))
        for p in me.polygons:
            if p.material_index not in slot:
                continue
            loops = list(p.loop_indices)
            at = {li: k for k, li in enumerate(loops)}
            verts = np.array([co[me.loops[li].vertex_index] for li in loops], float)
            nrm = np.zeros(3)
            area = 0.0
            for t in tris[p.index]:
                a, b, c = (verts[at[li]] for li in t)
                x = np.cross(b - a, c - a)
                nrm += x
                area += np.linalg.norm(x) / 2
            ln = np.linalg.norm(nrm)
            nrm = nrm / ln if ln > 1e-12 else np.array([0.0, 0.0, 1.0])
            c = verts.mean(0)
            samples = [c] + [c + (v - c) * .65 for v in verts]
            sky = max(1 - rays(bvh, s, nrm, dirs, 50.0) for s in samples)
            if sky > .08:
                cls = 1 if nrm[2] < -.7 else 0
            else:
                cls = 3 if min(rays(bvh, s, nrm, dirs, .025) for s in samples) > .97 else 2
            faces.append(dict(key=(o.name, p.index), obj=o, loops=loops, verts=verts, area=area, normal=nrm, cls=cls,
                              tris=[tuple(at[li] for li in t) for t in tris[p.index]],
                              edges=[(o.name,) + tuple(sorted(e)) for e in p.edge_keys]))
    return faces


def write_uvs(faces, uvs):
    for f, uv in zip(faces, uvs):
        layer = f['obj'].data.uv_layers['UVMap'].data
        for li, q in zip(f['loops'], uv):
            layer[li].uv = (float(q[0]), float(q[1]))


def rasterise(faces, uvs):
    """Position and face normal per atlas texel.  Texel row 0 is v = 0."""
    pos = np.zeros((SIZE, SIZE, 3), np.float32)
    nrm = np.zeros((SIZE, SIZE, 3), np.float32)
    state = np.zeros((SIZE, SIZE), np.uint8)    # 0 empty, 1 near an island, 2 inside
    owner = np.full((SIZE, SIZE), -1, np.int32)
    clash = 0
    for fi, (f, uv) in enumerate(zip(faces, uvs)):
        for t in f['tris']:
            r = U.raster(uv[list(t)] * SIZE, inflate=1.0)
            if r is None:
                continue
            xs, ys, w, inside = r
            ok = (xs >= 0) & (xs < SIZE) & (ys >= 0) & (ys < SIZE)
            xs, ys, w, inside = xs[ok], ys[ok], w[ok], inside[ok]
            w = np.clip(w, 0, 1)
            w /= w.sum(1, keepdims=True)
            p = w @ f['verts'][list(t)]
            val = np.where(inside, 2, 1).astype(np.uint8)
            take = val > state[ys, xs]
            strict = (w.min(1) > .02) & inside
            clash += int(((state[ys, xs] == 2) & strict & (owner[ys, xs] >= 0)
                          & (np.linalg.norm(pos[ys, xs] - p, axis=1) > .02)).sum())
            xs, ys = xs[take], ys[take]
            pos[ys, xs] = p[take]
            nrm[ys, xs] = f['normal']
            state[ys, xs] = val[take]
            owner[ys, xs] = fi
    return pos, nrm, state, owner, clash


def voxel_cache(bvh, p, n, face, cell, dirs, dist, samples=1):
    """rays() per (face, position cell), so a value never leaks to a surface a few mm behind.  With several samples
    the most open one wins (the smallest share of blocked rays).  Returns the value for every point."""
    key = np.concatenate([face[:, None], np.floor(p / cell).astype(np.int64)], 1)
    _, inv, count = np.unique(key, axis=0, return_inverse=True, return_counts=True)
    inv = inv.reshape(-1)
    order = np.argsort(inv, kind='stable')
    start = np.cumsum(count) - count
    val = np.ones(len(count), np.float32)
    for k in range(samples):
        at = order[start + (count * (2 * k + 1)) // (2 * samples)]
        val = np.minimum(val, [rays(bvh, p[i], n[i], dirs, dist) for i in at])
    return val[inv], len(count)


def edge_trees(objs, bvh):
    """KD trees of points along exposed convex edges, inner corners and the wheel arch lips."""
    sets = {'edge': [], 'seam': [], 'arch': []}
    dirs = [Vector(d) for d in hemisphere(12)]
    for o in objs:
        w = T.world(o)
        bm = bmesh.new()
        bm.from_mesh(o.data)
        bm.transform(w)
        bm.normal_update()
        slot = {i for i, s in enumerate(o.material_slots) if s.material and s.material.name == MAT}
        for e in bm.edges:
            if len(e.link_faces) != 2 or not any(f.material_index in slot for f in e.link_faces):
                continue
            ang = e.calc_face_angle_signed(0.0)
            if abs(ang) < np.radians(35):
                continue
            a, b = e.verts[0].co, e.verts[1].co
            nrm = (e.link_faces[0].normal + e.link_faces[1].normal).normalized()
            if nrm.length < .5:
                continue
            k = max(1, int((b - a).length / .004))
            for i in range(k + 1):
                q = a.lerp(b, i / k)
                open_sky = 1 - rays(bvh, q + nrm * .003, nrm, dirs, 2.0) if i % 4 == 0 else None
                if open_sky is not None:
                    exposed = open_sky > .1
                if not exposed:
                    continue
                if ang > 0:
                    sets['edge'].append(q.copy())
                    if abs(q.x) > .86 and q.z > .40 and any(
                            .37 < ((q.y - yw) ** 2 + (q.z - .372) ** 2) ** .5 < .58 for yw in paint.WHEELS_Y):
                        sets['arch'].append(q.copy())
                else:
                    sets['seam'].append(q.copy())
        bm.free()
    out = {}
    for k, pts in sets.items():
        t = kdtree.KDTree(len(pts))
        for i, q in enumerate(pts):
            t.insert(q, i)
        t.balance()
        out[k] = t
        log('  %s points: %d' % (k, len(pts)))
    return out


def near(tree, p):
    find = tree.find
    return np.fromiter((find(q)[2] or 9.0 for q in p.tolist()), np.float32, len(p))


def blur(img, mask, passes=2):
    """3x3 average over island texels only."""
    for _ in range(passes):
        s = np.zeros_like(img)
        c = np.zeros_like(img)
        for dy in (-1, 0, 1):
            for dx in (-1, 0, 1):
                s += np.roll(img * mask, (dy, dx), (0, 1))
                c += np.roll(mask.astype(img.dtype), (dy, dx), (0, 1))
        img = np.where(mask, s / np.maximum(c, 1), img)
    return img


def dilate(img, filled, passes):
    """Grow island colours into the gutters."""
    img, filled = img.copy(), filled.copy()
    for _ in range(passes):
        s = np.zeros_like(img)
        c = np.zeros(filled.shape, np.float32)
        for d, ax in ((1, 0), (-1, 0), (1, 1), (-1, 1)):
            f = np.roll(filled, d, ax)
            s += np.roll(img, d, ax) * f[..., None]
            c += f
        new = ~filled & (c > 0)
        img[new] = s[new] / c[new][:, None]
        filled |= new
    return img, filled


def bake(faces, uvs, objs, bvh):
    pos, nrm, state, owner, clash = rasterise(faces, uvs)
    mask = state > 0
    log('texels %d (%.0f %% of the atlas), overlapping %d' % (mask.sum(), 100 * mask.mean(), clash))
    p, n, face = pos[mask].astype(float), nrm[mask].astype(float), owner[mask].astype(np.int64)
    sky, k1 = voxel_cache(bvh, p, n, face, .022, [Vector(d) for d in hemisphere(28)], 50.0, samples=3)
    sky = 1 - sky
    log('sky cells', k1)
    crev, k2 = voxel_cache(bvh, p, n, face, .009, [Vector(d) for d in hemisphere(14)], .045)
    log('crevice cells', k2)
    img = np.zeros(mask.shape, np.float32)
    img[mask] = crev
    crev = blur(img, mask, 3)[mask]
    img[mask] = sky
    sky = blur(img, mask, 2)[mask]
    trees = edge_trees(objs, bvh)
    d = {k: near(t, p) for k, t in trees.items()}
    log('distances done')
    col, rough, metal, masks = paint.layers(p, n, sky, crev, d['edge'], d['seam'], d['arch'])
    for k, v in masks.items():
        outside = masks['exterior'] > .5
        log('  %-8s mean over exterior texels %.3f' % (k, float(v[outside].mean())))

    albedo = np.zeros((SIZE, SIZE, 3), np.float32)
    albedo[:] = paint.BASE
    albedo[mask] = col
    mr = np.zeros((SIZE, SIZE, 3), np.float32)
    mr[:] = (255, paint.ROUGH[0] * 255, paint.METAL_PAINT * 255)   # glTF: G roughness, B metallic
    mr[mask, 1] = rough * 255
    mr[mask, 2] = metal * 255
    albedo, _ = dilate(albedo, mask, 6)
    mr, _ = dilate(mr, mask, 6)
    return albedo, mr


def save_png(path, img):
    a = np.clip(np.round(img[::-1]), 0, 255).astype(np.uint8)    # PNG row 0 is v = 1
    Image.fromarray(a, 'RGB').save(path, optimize=True)
    log('wrote %s %d KB' % (path, os.path.getsize(path) // 1024))


def wire_material(albedo_path, mr_path):
    mat = bpy.data.materials[MAT]
    nt = mat.node_tree
    bsdf = next(n for n in nt.nodes if n.type == 'BSDF_PRINCIPLED')

    def tex(path, name, colour_space, y):
        img = bpy.data.images.load(path, check_existing=False)
        img.name = name
        img.colorspace_settings.name = colour_space
        node = nt.nodes.new('ShaderNodeTexImage')
        node.image = img
        node.location = (bsdf.location.x - 620, bsdf.location.y + y)
        uv = nt.nodes.new('ShaderNodeUVMap')
        uv.uv_map = 'UVMap'
        uv.location = (node.location.x - 200, node.location.y)
        nt.links.new(uv.outputs['UV'], node.inputs['Vector'])
        return node

    a = tex(albedo_path, 'uaz452_paint_albedo', 'sRGB', 100)
    m = tex(mr_path, 'uaz452_paint_mr', 'Non-Color', -220)
    sep = nt.nodes.new('ShaderNodeSeparateColor')
    sep.location = (bsdf.location.x - 280, bsdf.location.y - 220)
    # white base and unit factors come out of the exporter, so the game's wet shader scales the textures
    bsdf.inputs['Base Color'].default_value = (1, 1, 1, 1)
    bsdf.inputs['Roughness'].default_value = 1.0
    bsdf.inputs['Metallic'].default_value = 1.0
    nt.links.new(a.outputs['Color'], bsdf.inputs['Base Color'])
    nt.links.new(m.outputs['Color'], sep.inputs['Color'])
    nt.links.new(sep.outputs['Green'], bsdf.inputs['Roughness'])
    nt.links.new(sep.outputs['Blue'], bsdf.inputs['Metallic'])


def main():
    args = sys.argv[sys.argv.index('--') + 1:] if '--' in sys.argv else []

    def arg(name, default=None):
        return os.path.abspath(args[args.index(name) + 1]) if name in args else default

    save = arg('--save')
    export = arg('--export', os.path.join(T.ROOT, 'assets', 'models') if save else None)
    textures = arg('--textures', os.path.join(T.ROOT, 'assets', 'textures') if save else export)
    if textures is None:
        raise SystemExit('give --save, or --export/--textures for a trial run')
    if save and os.path.abspath(bpy.data.filepath) == save:
        raise SystemExit('start from uaz452_master_pre1.blend, not from the output file')
    if any(n.type == 'TEX_IMAGE' for n in bpy.data.materials[MAT].node_tree.nodes):
        raise SystemExit('the paint already has textures: start from the pre1 backup')

    objs = paint_objects()
    bvh = occluders()
    faces = collect_faces(objs, bvh)
    cls = [sum(f['cls'] == k for f in faces) for k in range(4)]
    log('%d objects, %d painted faces (outside %d, under %d, interior %d, sealed %d)' % (len(objs), len(faces), *cls))
    uvs, ppm, charts = U.unwrap(faces, SIZE, DENSITY, log)
    log('atlas %d px, %d charts, %.0f px/m outside' % (SIZE, charts, ppm))
    write_uvs(faces, uvs)
    albedo, mr = bake(faces, uvs, objs, bvh)

    os.makedirs(textures, exist_ok=True)
    a_path, m_path = os.path.join(textures, ALBEDO), os.path.join(textures, ROUGHMETAL)
    save_png(a_path, albedo)
    save_png(m_path, mr)
    wire_material(a_path, m_path)
    if export:
        os.makedirs(export, exist_ok=True)
        path, k = T.export_module('04', out_dir=export)
        log('exported %s, %d objects, %d bytes' % (path, k, os.path.getsize(path)))
    if save:
        bpy.context.preferences.filepaths.save_version = 0     # leave uaz452_master.blend1 alone
        for name in ('uaz452_paint_albedo', 'uaz452_paint_mr'):
            img = bpy.data.images[name]
            img.filepath = bpy.path.relpath(img.filepath_raw, start=os.path.dirname(save))
        bpy.ops.wm.save_as_mainfile(filepath=save, relative_remap=False, compress=True)
        log('saved', save)


main()
