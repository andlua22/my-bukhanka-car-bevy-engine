"""Phase 1.8 atlas: chart and pack the painted faces of module 04 into one 0..1 square.

Only the loops of faces that use the paint material are written; loops of every other material keep their Phase 0A
UVs.  Charts are planar projections of connected faces, rejected from a chart when they would overlap it, packed on a
4 px occupancy grid.  Everything is ordered by stable keys, so a re-run gives the same atlas."""
import numpy as np

CELL = 4            # packing grid, texels
PAD = 3             # empty border around a chart, texels
CONE = np.cos(np.radians(46.0))
TEST_PPM = 260.0    # resolution of the overlap test inside a chart


def raster(tri, inflate=0.0):
    """Texel coordinates (ix, iy) and barycentrics of the pixel centres inside the 2D triangle.

    With inflate > 0 also the centres within that many texels of it; `inside` marks the exact ones."""
    (ax, ay), (bx, by), (cx, cy) = tri
    d = (by - cy) * (ax - cx) + (cx - bx) * (ay - cy)
    if abs(d) < 1e-9:
        return None
    x0, x1 = int(np.floor(min(ax, bx, cx) - inflate)), int(np.ceil(max(ax, bx, cx) + inflate))
    y0, y1 = int(np.floor(min(ay, by, cy) - inflate)), int(np.ceil(max(ay, by, cy) + inflate))
    xs, ys = np.meshgrid(np.arange(x0, x1 + 1), np.arange(y0, y1 + 1))
    px, py = xs + .5, ys + .5
    w0 = ((by - cy) * (px - cx) + (cx - bx) * (py - cy)) / d
    w1 = ((cy - ay) * (px - cx) + (ax - cx) * (py - cy)) / d
    w = np.stack([w0, w1, 1 - w0 - w1], -1)
    # signed distance to each edge in texels: barycentric * height over that edge
    area = abs(d)
    h = np.array([area / max(np.hypot(cx - bx, cy - by), 1e-9), area / max(np.hypot(ax - cx, ay - cy), 1e-9),
                  area / max(np.hypot(bx - ax, by - ay), 1e-9)])
    dist = (w * h).min(-1)
    inside = dist >= -1e-6
    keep = dist >= -inflate - 1e-6
    return xs[keep], ys[keep], w[keep], inside[keep]


def basis(n):
    """In-plane axes for a projection along n, with +v up on vertical faces."""
    up = np.array([0.0, 0.0, 1.0])
    if abs(n[2]) > .92:
        u = np.cross(np.array([0.0, 1.0, 0.0]), n)
    else:
        u = np.cross(up, n)
    u /= np.linalg.norm(u)
    return u, np.cross(n, u)


def make_charts(faces):
    """faces: list of dicts {key, verts: (k,3), tris: [(i,j,k)], normal, area, cls, edges: [keys]}."""
    edge_faces = {}
    for i, f in enumerate(faces):
        for e in f['edges']:
            edge_faces.setdefault(e, []).append(i)
    order = sorted(range(len(faces)), key=lambda i: (-round(faces[i]['area'], 7), faces[i]['key']))
    done = [False] * len(faces)
    charts = []
    for seed in order:
        if done[seed]:
            continue
        n = faces[seed]['normal']
        u, v = basis(n)
        cls = faces[seed]['cls']
        members, taken = [], set()

        def fits(i):
            f = faces[i]
            p = np.stack([f['verts'] @ u, f['verts'] @ v], 1) * TEST_PPM
            px = set()
            for t in f['tris']:
                r = raster(p[list(t)])
                if r is None:
                    continue
                px.update(zip(r[0][r[3]].tolist(), r[1][r[3]].tolist()))
            hit = len(px & taken)
            if hit > 3 and hit > .02 * len(px):
                return False
            taken.update(px)
            return True

        fits(seed)
        done[seed] = True
        queue = [seed]
        while queue:
            i = queue.pop(0)
            members.append(i)
            for e in faces[i]['edges']:
                for j in edge_faces[e]:
                    if done[j] or faces[j]['cls'] != cls or float(faces[j]['normal'] @ n) < CONE:
                        continue
                    if fits(j):
                        done[j] = True
                        queue.append(j)
        pts = np.concatenate([np.stack([faces[i]['verts'] @ u, faces[i]['verts'] @ v], 1) for i in members])
        lo = pts.min(0)
        charts.append(dict(members=members, u=u, v=v, lo=lo, size=pts.max(0) - lo, cls=cls))
    return charts


def chart_mask(faces, ch, ppm):
    """Occupancy of one chart on the packing grid, border included."""
    w, h = (np.ceil(ch['size'] * ppm).astype(int) + 2 * PAD + 1)
    img = np.zeros((h, w), bool)
    for i in ch['members']:
        f = faces[i]
        p = (np.stack([f['verts'] @ ch['u'], f['verts'] @ ch['v']], 1) - ch['lo']) * ppm + PAD
        for t in f['tris']:
            r = raster(p[list(t)], inflate=PAD)
            if r is None:
                # sliver: mark its corners
                q = np.clip(p[list(t)].astype(int), 0, [w - 1, h - 1])
                img[q[:, 1], q[:, 0]] = True
                continue
            ok = (r[0] >= 0) & (r[0] < w) & (r[1] >= 0) & (r[1] < h)
            img[r[1][ok], r[0][ok]] = True
    H, W = -(-h // CELL), -(-w // CELL)
    pad = np.zeros((H * CELL, W * CELL), bool)
    pad[:h, :w] = img
    return pad.reshape(H, CELL, W, CELL).any((1, 3))


def first_free(occ, spec, mask):
    """Lowest, then leftmost, offset where mask fits.  spec is rfft2(occ)."""
    n = occ.shape[0]
    h, w = mask.shape
    if h > n or w > n:
        return None
    if mask.mean() > .85 or h * w <= 36:
        s = np.zeros((n + 1, n + 1), np.int32)
        s[1:, 1:] = occ.cumsum(0).cumsum(1)
        hit = s[h:, w:] - s[:-h, w:] - s[h:, :-w] + s[:-h, :-w]
    else:
        hit = np.fft.irfft2(spec * np.conj(np.fft.rfft2(mask, s=occ.shape)), s=occ.shape)[:n - h + 1, :n - w + 1]
    free = hit < .5
    if not free.any():
        return None
    y = int(np.argmax(free.any(1)))
    return y, int(np.argmax(free[y]))


def pack(faces, charts, size, ppm, density):
    """Place every chart; returns [(offset_texels, rotated)] in chart order, or None when they do not fit."""
    n = size // CELL
    occ = np.zeros((n, n), bool)
    spec = np.fft.rfft2(occ)
    masks = [chart_mask(faces, ch, ppm * density[ch['cls']]) for ch in charts]
    order = sorted(range(len(charts)), key=lambda i: (-max(masks[i].shape), -int(masks[i].sum()), i))
    out = [None] * len(charts)
    for i in order:
        best = None
        for rot in (False, True):
            m = masks[i][::-1].T if rot else masks[i]
            at = first_free(occ, spec, m)
            if at and (best is None or (at[0] + m.shape[0], at[1]) < (best[0][0] + best[2].shape[0], best[0][1])):
                best = (at, rot, m)
        if best is None:
            return None
        (y, x), rot, m = best
        occ[y:y + m.shape[0], x:x + m.shape[1]] |= m
        spec = np.fft.rfft2(occ)
        out[i] = ((x * CELL, y * CELL), rot)
    return out


def face_uv(face, ch, place, ppm, density, size):
    """UVs (k,2) of one face for a placed chart."""
    (ox, oy), rot = place
    k = ppm * density[ch['cls']]
    p = (np.stack([face['verts'] @ ch['u'], face['verts'] @ ch['v']], 1) - ch['lo']) * k + PAD
    if rot:
        # same turn as the packing mask mask[::-1].T: (x, y) -> (H - y, x), H being the mask height in texels
        H = -(-(int(np.ceil(ch['size'][1] * k)) + 2 * PAD + 1) // CELL) * CELL
        p = np.stack([H - p[:, 1], p[:, 0]], 1)
    return (p + (ox, oy)) / size


def unwrap(faces, size, density, log=print):
    charts = make_charts(faces)
    area = sum(faces[i]['area'] * density[ch['cls']] ** 2 for ch in charts for i in ch['members'])
    log('charts %d, weighted area %.2f m2' % (len(charts), area))
    lo, hi = .35 * size / np.sqrt(area), 1.0 * size / np.sqrt(area)
    best = None
    for _ in range(6):
        mid = (lo + hi) / 2
        res = pack(faces, charts, size, mid, density)
        log('  pack at %.0f px/m: %s' % (mid, 'fits' if res else 'too big'))
        if res:
            best, lo = (mid, res), mid
        else:
            hi = mid
    if best is None:
        raise RuntimeError('charts do not fit the atlas')
    ppm, places = best
    uvs = [None] * len(faces)
    for ch, pl in zip(charts, places):
        for i in ch['members']:
            uvs[i] = face_uv(faces[i], ch, pl, ppm, density, size)
    return uvs, ppm, len(charts)
