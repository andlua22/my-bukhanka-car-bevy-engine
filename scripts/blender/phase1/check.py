"""Phase 1.8 acceptance: compare module 04 before and after painting (plain Python, no Blender).

    git show aaddb67:assets/models/04_body_bukhanka.glb > /some/scratch/04_before.glb
    python3 -I scripts/blender/phase1/check.py /some/scratch/04_before.glb assets/models/04_body_bukhanka.glb

PASS means: same nodes, parents and transforms; same triangles (corner positions) per material; UVs of every other
material unchanged; same material names; only the paint material differs; its UVs lie in 0..1; size grows under 8 MB."""
import json
import struct
import sys

PAINT = 'MAT_Body_KhakiGreen'
FORMATS = {5121: 'B', 5123: 'H', 5125: 'I', 5126: 'f'}
WIDTH = {'SCALAR': 1, 'VEC2': 2, 'VEC3': 3, 'VEC4': 4}


class Glb:
    def __init__(self, path):
        data = open(path, 'rb').read()
        n = struct.unpack_from('<I', data, 12)[0]
        self.json = json.loads(data[20:20 + n])
        self.bin = data[28 + n:]
        self.size = len(data)

    def accessor(self, i):
        a = self.json['accessors'][i]
        v = self.json['bufferViews'][a['bufferView']]
        fmt = '<%d%s' % (WIDTH[a['type']], FORMATS[a['componentType']])
        step = v.get('byteStride') or struct.calcsize(fmt)
        at = v.get('byteOffset', 0) + a.get('byteOffset', 0)
        return [struct.unpack_from(fmt, self.bin, at + k * step) for k in range(a['count'])]

    def nodes(self):
        j = self.json
        parent = {c: n['name'] for n in j['nodes'] for c in n.get('children', [])}
        out = {}
        for i, n in enumerate(j['nodes']):
            trs = [n.get('translation', [0, 0, 0]), n.get('rotation', [0, 0, 0, 1]), n.get('scale', [1, 1, 1])]
            out[n['name']] = (parent.get(i), [round(v, 5) for t in trs for v in t], n.get('mesh'))
        return out

    def triangles(self, mesh):
        """{material: (sorted corner positions per triangle, the same with UVs)}"""
        out = {}
        for p in self.json['meshes'][mesh]['primitives']:
            name = self.json['materials'][p['material']]['name'] if 'material' in p else None
            pos = self.accessor(p['attributes']['POSITION'])
            uv = self.accessor(p['attributes']['TEXCOORD_0']) if 'TEXCOORD_0' in p['attributes'] else None
            idx = [v[0] for v in self.accessor(p['indices'])]
            plain, mapped, uvs = out.setdefault(name, ([], [], []))
            for k in range(0, len(idx), 3):
                corners = idx[k:k + 3]
                plain.append(sorted(tuple(round(x, 4) for x in pos[c]) for c in corners))
                if uv:
                    mapped.append(sorted(tuple(round(x, 3) for x in pos[c] + uv[c]) for c in corners))
                    uvs += [uv[c] for c in corners]
        for t in out.values():
            t[0].sort()
            t[1].sort()
        return out

    def material(self, m):
        """Material with texture indices replaced by image names."""
        m = json.loads(json.dumps(m))

        def walk(x):
            if isinstance(x, dict):
                if 'index' in x:
                    tex = self.json['textures'][x.pop('index')]
                    x['image'] = self.json['images'][tex['source']].get('name')
                for v in x.values():
                    walk(v)
        walk(m)
        return m


def main(before, after):
    a, b = Glb(before), Glb(after)
    bad = []
    na, nb = a.nodes(), b.nodes()
    if list(na) != list(nb):
        bad.append('node list differs: missing %s, added %s' % (sorted(set(na) - set(nb)), sorted(set(nb) - set(na))))
    tris, painted, lo, hi = [0, 0], 0, [9.0, 9.0], [-9.0, -9.0]
    for name in sorted(set(na) & set(nb)):
        (pa, ta, ma), (pb, tb, mb) = na[name], nb[name]
        if pa != pb:
            bad.append('%s: parent %s -> %s' % (name, pa, pb))
        if ta != tb:
            bad.append('%s: transform %s -> %s' % (name, ta, tb))
        if (ma is None) != (mb is None):
            bad.append('%s: mesh appeared or vanished' % name)
        if ma is None or mb is None:
            continue
        x, y = a.triangles(ma), b.triangles(mb)
        if set(x) != set(y):
            bad.append('%s: materials %s -> %s' % (name, sorted(x), sorted(y)))
        for mat in set(x) & set(y):
            tris[0] += len(x[mat][0])
            tris[1] += len(y[mat][0])
            if x[mat][0] != y[mat][0]:
                bad.append('%s / %s: triangles differ' % (name, mat))
            if mat == PAINT:
                painted += len(y[mat][0])
                for u, v in y[mat][2]:
                    lo = [min(lo[0], u), min(lo[1], v)]
                    hi = [max(hi[0], u), max(hi[1], v)]
            elif x[mat][1] != y[mat][1]:
                bad.append('%s / %s: UVs changed' % (name, mat))
    ma = {m['name']: a.material(m) for m in a.json['materials']}
    mb = {m['name']: b.material(m) for m in b.json['materials']}
    changed = sorted(k for k in set(ma) | set(mb) if ma.get(k) != mb.get(k))
    if changed != [PAINT]:
        bad.append('materials changed: %s' % changed)
    if min(lo) < 0 or max(hi) > 1:
        bad.append('paint UVs leave 0..1: %s %s' % (lo, hi))
    if b.size - a.size >= 8 * 1024 * 1024:
        bad.append('GLB grew by %d bytes' % (b.size - a.size))
    print('nodes %d -> %d, Col_ %d -> %d' % (len(na), len(nb), sum(k.startswith('Col_') for k in na),
                                           sum(k.startswith('Col_') for k in nb)))
    print('triangles %d -> %d, painted %d' % (tris[0], tris[1], painted))
    print('paint UV range %s .. %s' % ([round(v, 4) for v in lo], [round(v, 4) for v in hi]))
    print('size %d -> %d bytes (+%d)' % (a.size, b.size, b.size - a.size))
    for m in (ma.get(PAINT), mb.get(PAINT)):
        print(json.dumps(m))
    for i in b.json.get('images', []):
        if i.get('name', '').startswith('uaz452_paint'):
            print('image %s %s %d bytes' % (i['name'], i['mimeType'],
                                            b.json['bufferViews'][i['bufferView']]['byteLength']))
    for line in bad:
        print('FAIL', line)
    print('PASS' if not bad else '%d FAIL' % len(bad))
    return 1 if bad else 0


if __name__ == '__main__':
    sys.exit(main(*sys.argv[1:3]))
