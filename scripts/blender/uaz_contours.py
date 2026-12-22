"""Every opening of the UAZ-452 body, read off the blueprint. (y, z) = side view, (x, z) = front/rear view.

Loops returned in (s, z) of uaz_body. Shell holes and the parts that fill them both come from here."""
from uaz_body import *

GAP = .006  # visible seam around every door

# --- side view, same on both sides unless noted
DOOR = [(-1.800, .530), (-1.532, .530), (-1.470, .640), (-1.418, .728), (-1.360, .757), (-.833, .757),
        (-.833, 1.838), (-1.432, 1.838), (-1.545, 1.590), (-1.671, 1.308), (-1.722, 1.120), (-1.765, .900),
        (-1.788, .720)]
DOOR_R = [.03, .03, .10, .10, .06, .03, .03, .03, 0, 0, 0, 0, 0]
DOOR_GLASS = [(-1.560, 1.363), (-.905, 1.363), (-.905, 1.778), (-1.374, 1.778)]
DOOR_VENT_Y = -1.252              # divider bar between the vent pane and the drop glass
CARGO = [(-.345, .482), (.590, .482), (.590, 1.838), (-.345, 1.838)]          # -X side only
WIN = {1: [(-.755, 1.363), (-.380, 1.363), (-.380, 1.778), (-.755, 1.778)],
       2: [(-.282, 1.363), (.552, 1.363), (.552, 1.778), (-.282, 1.778)],     # on -X this is the cargo door glass
       3: [(.632, 1.363), (1.470, 1.363), (1.470, 1.778), (.632, 1.778)],
       4: [(1.557, 1.363), (1.940, 1.363), (1.875, 1.778), (1.557, 1.778)]}
# part name -> (side, window). Suffix L is +X, R is -X (PLAN section 4)
SIDE_GLASS = {'Part_Body_SideGlass_L1': (1, 1), 'Part_Body_SideGlass_L2': (1, 2), 'Part_Body_SideGlass_L3': (1, 3),
              'Part_Body_SideGlass_L4': (1, 4), 'Part_Body_SideGlass_R1': (-1, 1), 'Part_Body_SideGlass_R2': (-1, 3),
              'Part_Body_SideGlass_R3': (-1, 4)}
FUEL_FLAP = {1: (.047, .905), -1: (-.560, .905)}  # centre (y, z), 0.10 x 0.17, arched top
# --- front view
SCREEN = [(-.795, 1.392), (.795, 1.392), (.735, 1.826), (-.735, 1.826)]
GRILLE = [(-.405, .700), (.405, .700), (.290, .935), (-.290, .935)]
GRILLE_R = [.02, .02, .05, .05]
NOSE_PANEL = [(-.2275, .978), (.2275, .978), (.2275, 1.106), (-.2275, 1.106)]
HEADLIGHT = (.565, 1.020, .084)   # |x|, z, hole radius
SIGNAL = (.632, .800)             # |x|, z
# --- rear view: opening of the two barn doors, then one leaf's glass
REAR = (.722, .727, 1.832)        # |x|, z0, z1
REAR_GLASS = [(.070, 1.450), (.604, 1.450), (.604, 1.765), (.070, 1.765)]
TAIL = (.845, .945)               # |x|, z of the tail lamp centre
WHEEL_Y = (-1.150, 1.150)

# lower edge of the outer skin, nose centre line -> tail centre line, as (y, z)
_ARCH_F = [(-1.548, .478), (-1.520, .525), (-1.468, .630), (-1.418, .700), (-1.352, .735), (-.935, .735),
           (-.872, .702), (-.818, .610), (-.786, .510), (-.764, .432)]
_ARCH_R = [(.761, .432), (.790, .510), (.828, .620), (.872, .662), (.925, .680), (1.360, .680), (1.420, .658),
           (1.468, .610), (1.505, .515), (1.548, .470)]


ROWS = (1.205, 1.245, 1.275, 1.300, 1.325)  # belt crease: door and shell edges both get a vertex on these heights


def crease(loop):
    out = []
    for i, p in enumerate(loop):
        a, b = Vector(loop[i - 1]), Vector(p)
        x = [a.lerp(b, (z - a.y) / (b.y - a.y)) for z in ROWS if (a.y - z) * (b.y - z) < -1e-12]
        out += sorted((q for q in x if min((q - a).length, (q - b).length) > .004), key=lambda q: (q - a).length) + [b]
    return out


def door_loop(side, d=0.0):
    l = side_loop(crease(rounded(densify([Vector(p) for p in DOOR], 9), DOOR_R, 5, .09)), side)
    return inset(l, d) if d else l


def cargo_loop(d=0.0):
    l = side_loop(crease(rounded(CARGO, .03, 4, .14)), -1)
    return inset(l, d) if d else l


def rear_loop_leaf(side, d=0.0):
    """One rear leaf; its inner edge sits on the tail centre line."""
    x, z0, z1 = REAR
    s = lambda q, z: side * (SMAX if q == 0 else s_of_x(q, z, True))
    p = crease(rounded([(0, z0), (x, z0), (x, z1), (0, z1)], [0, .03, .03, 0], 4, .12))
    l = [Vector((s(abs(q.x) if q.x > 1e-6 else 0, q.y), q.y)) for q in p]
    return inset(l, d) if d else l


def glass_loop(poly, side=1, d=0.0, r=.060, kind='side'):
    p = rounded(poly, r, 6, .11)
    if kind == 'side':
        l = side_loop(p, side)
    elif kind == 'front':
        l = front_loop(p)
    else:
        l = [Vector((side * s_of_x(q.x, q.y, True), q.y)) for q in p]
    return inset(l, d) if d else l


def screen_loop(d=0.0):
    return glass_loop(SCREEN, 1, d, .070, 'front')


def grille_loop(d=0.0):
    l = front_loop(rounded(GRILLE, GRILLE_R, 6, .06))
    return inset(l, d) if d else l


def circle_loop(x, z, r, n=28):
    """Circle in the front view around (x, z)."""
    return front_loop([(x + r * math.cos(2 * math.pi * i / n), z + r * math.sin(2 * math.pi * i / n)) for i in range(n)])


def lower_edge():
    """(s, z) of the skin's lower edge on the +X half, from s = 0 to s = SMAX."""
    front = [(0, .560), (.30, .560), (.60, .552), (.78, .530)]
    out = [Vector((0.0 if x == 0 else s_of_x(x, z), z)) for x, z in front]
    side = [(-1.90, .509), (-1.83, .487), (-1.80, .484)] + _ARCH_F + _ARCH_R + [(1.70, .468)]
    out += [Vector((s_of_y(y, z), z)) for y, z in side]
    rear = [(.905, .470), (.84, .478), (.77, .530), (.735, .640), (.68, .690), (.35, .692), (0, .692)]
    out += [Vector((SMAX if x == 0 else s_of_x(x, z, True), z)) for x, z in rear]
    assert all(b.x >= a.x - 1e-4 for a, b in zip(out, out[1:])), 'the lower edge runs backwards'
    return densify(out, .16, closed=False)
