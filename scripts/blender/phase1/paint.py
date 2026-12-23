"""Phase 1.8 texture layers, computed per texel from world position, so nothing breaks at a UV seam.

Colours are sRGB 0..255.  Roughness stays inside ROUGH (the dirt mask drives it)."""
import numpy as np

BASE = np.array([79, 91, 51], float)         # #4F5B33
FADED = np.array([92, 102, 66], float)
DUST = np.array([142, 124, 94], float)
MUD = np.array([106, 90, 66], float)
RUST_DARK = np.array([70, 40, 26], float)
RUST = np.array([120, 66, 32], float)
RUST_STAIN = np.array([128, 88, 46], float)
PRIMER = np.array([134, 124, 102], float)
BARE = np.array([112, 112, 108], float)
ROUGH = (.36, .55)
METAL_PAINT = .14
WHEELS_Y = (-1.15, 1.15)                     # axle positions, Blender y (front is -Y)


def _hash(ix, iy, iz, seed):
    h = (ix.astype(np.uint32) * np.uint32(374761393) + iy.astype(np.uint32) * np.uint32(668265263)
         + iz.astype(np.uint32) * np.uint32(2147483647) + np.uint32(seed * 1274126177 & 0xffffffff))
    h = (h ^ (h >> np.uint32(13))) * np.uint32(1274126177)
    h ^= h >> np.uint32(16)
    return h.astype(np.float32) / np.float32(4294967295.0)


def noise(p, seed):
    """Value noise 0..1 on points (n,3)."""
    i = np.floor(p).astype(np.int64)
    f = (p - i).astype(np.float32)
    f = f * f * (3 - 2 * f)
    out = np.zeros(len(p), np.float32)
    for dx in (0, 1):
        for dy in (0, 1):
            for dz in (0, 1):
                w = ((f[:, 0] if dx else 1 - f[:, 0]) * (f[:, 1] if dy else 1 - f[:, 1])
                     * (f[:, 2] if dz else 1 - f[:, 2]))
                out += w * _hash(i[:, 0] + dx, i[:, 1] + dy, i[:, 2] + dz, seed)
    return out


def fbm(p, freq, seed, octaves=3):
    """Fractal noise 0..1, mean .5; freq may be a scalar or one value per axis."""
    q = p * np.asarray(freq, float)
    out, amp, tot = 0, 1.0, 0.0
    for o in range(octaves):
        out = out + amp * noise(q * 2 ** o + 17.31 * o, seed + o)
        tot += amp
        amp *= .55
    return (out / tot).astype(np.float32)


def step(a, b, x):
    """smoothstep from a to b; a > b gives a falling edge."""
    t = np.clip((x - a) / (b - a), 0, 1)
    return (t * t * (3 - 2 * t)).astype(np.float32)


def mix(c, other, a):
    return c + (other - c) * a[:, None]


def layers(p, n, sky, crevice, d_edge, d_seam, d_arch):
    """p, n: texel position and face normal; sky: share of open sky; crevice: share of short rays blocked;
    d_edge, d_seam, d_arch: metres to the nearest exposed convex edge, inner corner and wheel arch lip.
    Returns albedo (n,3), roughness, metallic and a dict of masks for the log."""
    x, y, z = p[:, 0], p[:, 1], p[:, 2]
    # outward faces down in a panel groove see little sky but still catch the road dust
    outer = step(.90, .93, np.abs(x)) * step(-.3, -.1, n[:, 0] * np.sign(x))
    ext = np.maximum(step(.05, .20, sky), step(.004, .03, sky) * outer)
    side = step(.6, .9, np.abs(n[:, 0])) * step(.78, .88, np.abs(x))
    vertical = step(.55, .25, np.abs(n[:, 2]))
    up = step(.6, .95, n[:, 2])

    # paint: slow tone drift, sun fading on the roof, a faint grain
    c = BASE[None] * (1 + (fbm(p, 2.2, 1) - .5)[:, None] * .14)
    c = mix(c, FADED, ext * up * step(1.6, 2.0, z) * (.25 + .6 * fbm(p, 3.1, 2)))
    c = c + ((noise(p * 160, 3) - .5) * 4.0)[:, None]

    # road dust: ragged height line, spray behind each wheel, wake on the back, thin film on flat tops
    ragged = z + (fbm(p, 4.5, 10) - .5) * .34 + (fbm(p, 19, 11) - .5) * .12
    low = step(1.12, .50, ragged)
    dust = low ** 1.4 * .80
    for yw in WHEELS_Y:
        dy = y - yw
        dust += .42 * side * step(.20, .50, dy) * step(1.20, .55, dy) * step(1.20, .60, ragged)
    rear = step(.6, .9, n[:, 1]) * step(1.6, 1.85, y)
    dust += .34 * rear * step(1.40, .70, ragged)
    dust *= .62 + .76 * fbm(p, 9, 12, 4)
    splash = step(.66, .76, fbm(p, 55, 13, 2)) * step(1.05, .55, z)
    dust += .45 * splash
    dust += .13 * up * fbm(p, 6, 14)
    dust = np.clip(dust, 0, 1) * ext
    # rain washes thin vertical tracks into it and leaves a few above
    streak = step(.56, .74, fbm(p, (34, 34, 1.6), 15)) * vertical * ext
    dust *= 1 - .38 * streak * step(.55, .9, z)
    film = .13 * step(.57, .75, fbm(p, (26, 26, 1.3), 16)) * vertical * ext * step(1.95, 1.2, z)

    mud = step(.72, .45, z) * fbm(p, 12, 17)
    dust_col = mix(np.broadcast_to(DUST, c.shape), MUD, mud) * (1 + (fbm(p, 40, 18) - .5)[:, None] * .22)
    c = mix(c, dust_col, np.clip(dust * .82 + film, 0, .80))

    # grime settles in gaps and inner corners; the cab only gets scuffs near the floor
    grime = step(.25, .75, crevice) * (.5 + .5 * fbm(p, 15, 20))
    c = c * (1 - grime * (.16 + .12 * ext))[:, None]
    scuff = (1 - ext) * step(1.05, .75, z) * step(.55, .75, fbm(p, 17, 21))
    c = mix(c, np.broadcast_to(MUD * .8, c.shape), scuff * .28)

    # rust: only near arch lips, sills, seams and gaps, broken into small spots
    lowz = step(1.15, .55, z)
    arch = step(.058, .008, d_arch) * side
    sill = step(.026, .004, d_edge) * step(.76, .54, z)
    seam = step(.017, .003, d_seam) * (.45 + .55 * lowz)
    gap = step(.35, .80, crevice) * (.30 + .70 * lowz)
    prox = np.maximum.reduce([arch, .92 * sill, .82 * seam, .66 * gap]) * (.12 + .88 * ext)
    patch = fbm(p, 8.0, 30)
    speck = fbm(p, 42, 31, 4)
    drive = prox * (step(.36, .66, patch) * .55 + .45) * (speck * 1.0 + patch * .35)
    core = step(.57, .66, drive)
    stain = step(.43, .60, drive) * (1 - core)
    # short brown runs under a rusty lip
    run = (step(.62, .78, fbm(p, (48, 48, 3.5), 32)) * step(.13, .02, d_arch) * side
           * step(.45, .65, patch) * (1 - core))
    c = mix(c, np.broadcast_to(RUST_STAIN, c.shape), np.clip(stain * .62 + run * .35, 0, 1))
    rust_col = mix(np.broadcast_to(RUST, c.shape), RUST_DARK, step(.40, .65, fbm(p, 70, 33)))
    c = mix(c, rust_col, core * .93)

    # paint chips on edges, and stone chips on the nose and behind the wheels
    on_edge = step(.016, .005, d_edge) * ext
    cn = fbm(p, 62, 40, 3) * .72 + fbm(p, 9, 41) * .28
    chip = step(.598, .645, cn) * on_edge
    stones_at = np.maximum(step(-.5, -.85, n[:, 1]) * step(1.25, .7, z), .8 * step(.16, .05, d_arch) * side) * ext
    stones = step(.775, .815, fbm(p, 85, 42, 2)) * stones_at
    chip = np.maximum(chip, stones) * (1 - core)
    kind = fbm(p, 21, 43)
    bare = step(.52, .60, kind) * chip
    rusty = step(.44, .36, kind) * chip
    chip_col = mix(np.broadcast_to(PRIMER, c.shape), BARE, step(.52, .60, kind))
    chip_col = mix(chip_col, RUST * .9, step(.44, .36, kind))
    c = mix(c, chip_col, chip * .9)

    dirt = np.maximum.reduce([dust, core, stain * .7, grime * .45 * ext, film * 2, run * .5, scuff * .5, chip * .4])
    dirt = np.clip(dirt + (fbm(p, 8, 50) - .5) * .12, 0, 1)
    rough = ROUGH[0] + (ROUGH[1] - ROUGH[0]) * dirt
    metal = METAL_PAINT + (0.02 - METAL_PAINT) * np.clip(np.maximum(dust, core), 0, 1)
    metal = metal + (.55 - metal) * bare * (1 - rusty)
    masks = dict(exterior=ext, dust=dust, rust=core, stain=stain, chip=chip)
    return np.clip(c, 0, 255), rough.astype(np.float32), metal.astype(np.float32), masks
