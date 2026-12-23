"""0D.1 anchors, 0D.3 slots, 0D.5 spouts, jack pads, 0D.7 colliders, 0D.8 UVs.

Grip frame: local +Z (Bevy +Y) up through the fist, local -Y (Bevy +Z) away from the palm.
Head frame: local +Z (Bevy +Y) = outward axis of the bolt the tool sits on."""
import math

import bpy
from mathutils import Matrix, Vector as V

import kit as K
import uaz_tools as T

X, Y, Z = V((1, 0, 0)), V((0, 1, 0)), V((0, 0, 1))


def obj(n):
    return bpy.data.objects[n]


def hi(n):
    return K.bbox(v.co for v in obj(n).data.vertices)[1]


def grips():
    """{node: (local point, up, away)}"""
    g = {}
    for s in (10, 13, 17, 19):
        g[f'Tool_Wrench_{s}mm'] = ((0, 0, 0), Y, -Z)
        g[f'Tool_Socket_{s}mm'] = ((0, 0, 0), Z, -Y)
    for n, y in (('Tool_Ratchet_Handle', -.01), ('Tool_Screwdriver_Flat', -.02), ('Tool_Pliers', -.03), ('Tool_Hammer', -.07),
                 ('Tool_OilFilterWrench', -.02), ('Tool_LugWrench_Cross', -.11)):
        g[n] = ((0, y, 0), Y, -Z)
    g['Tool_SparkPlugWrench'] = ((0, 0, 0), X, -Z)           # T handle
    g['Tool_Toolbox_Metal'] = ((0, 0, .273), X, -Z)          # the handle on the closed lid
    g['Item_Backpack_Canvas'] = ((0, .08, .425), X, -Z)      # carry loop
    g['Item_Jerrycan_20L'] = ((0, .02, .452), -Y, -Z)        # middle handle bar
    for n in ('Item_Canister_MotorOil_5L', 'Item_Canister_Coolant_5L'):
        g[n] = ((0, .072, .268), V((0, -.83, .55)), V((0, -.55, -.83)))   # sloped top handle
    g['Tool_OilDrainPan'] = ((-.218, 0, .099), -Y, X)        # left rim
    g['Item_Funnel'] = ((0, 0, .085), Z, -Y)                 # stem
    g['Item_Rag'] = ((0, 0, .02), Z, -Y)
    g['Tool_WorkLamp'] = ((0, 0, 0), Z, -Y)
    g['Tool_BottleJack'] = ((0, -.068, .088), Z, Y)          # pump socket
    g['Tool_BottleJack_5T'] = ((0, .11, .098), Z, -Y)
    g['Tool_FloorJack_Trolley'] = ((0, .7066, 1.0144), X, -Z)  # handle bar
    g['Item_FootPump'] = ((0, .08, hi('Item_FootPump').z - .012), Y, -Z)
    g['Item_Spare_AirFilter'] = ((hi('Item_Spare_AirFilter').x - .018, 0, 0), Y, -X)
    g['Item_Spare_OilFilter'] = ((0, 0, 0), X, -Z)
    for n in ('FuelFilter', 'SparkPlug', 'Rotor', 'Piston', 'ConRod'):
        g['Item_Spare_' + n] = ((0, 0, 0), Z, -Y)
    belt = obj('Item_Spare_VBelt')
    top = max((v.co for v in belt.data.vertices), key=lambda p: p.z)
    g['Item_Spare_VBelt'] = ((top.x, 0, top.z - .007), X, -Z)
    for n in ('Summer', 'Winter', 'Studded'):
        g['Item_Spare_Tire_' + n] = ((0, 0, hi('Item_Spare_Tire_' + n).z - .022), X, -Z)
    g['Item_Spare_Chains'] = ((0, 0, hi('Item_Spare_Chains').z - .008), X, -Z)
    return g


def heads():
    """{node: (local point, outward bolt axis)}"""
    h = {}
    for s in (10, 13, 17, 19):
        h[f'Tool_Wrench_{s}mm'] = (tuple(obj(f'Tool_Wrench_{s}mm')['jaw_centre']), Z)     # open jaw
        h[f'Tool_Socket_{s}mm'] = (tuple(obj(f'Tool_Socket_{s}mm')['mouth']), -Z)         # bore mouth -> drive end
    h['Tool_Ratchet_Handle'] = ((0, .145, -.024), Z)          # tip of the drive square
    h['Tool_Screwdriver_Flat'] = ((0, .176, 0), -Y)           # blade tip
    h['Tool_SparkPlugWrench'] = ((0, 0, -.229), Z)            # hex mouth
    h['Tool_LugWrench_Cross'] = ((0, .206, 0), -Y)            # end of the arm opposite the grip
    h['Tool_OilFilterWrench'] = ((0, .135, 0), Z)             # centre of the band
    return h


# Tool origins sit up to 53 mm behind the middle of the tool (head end = slot +Y -> box -X), hence x = -.006.
SLOTS_TOOLBOX = [((-.006, y, .033), 'long') for y in (-.075, -.025, .025, .075)] + \
    [((x, y, .114), 'small') for x in (.150, .205) for y in (-.052, .052)]
SLOTS_BACKPACK = [(x, y, .20) for y in (-.056, -.019) for x in (-.119, -.0595, 0, .0595, .119)]   # front half: the open flap overhangs the back


def anchors():
    for n, (p, up, away) in grips().items():
        K.anchor('Anchor_Grip_' + n, n, p, K.frame(up, away))
    for n, (p, axis) in heads().items():
        K.anchor('Anchor_Head_' + n, n, p, Matrix() if V(axis) == Z else K.axis_frame(axis))
    lanes = Matrix.Rotation(math.pi / 2, 4, 'Z')      # item long axis (its local Y) along the box
    for i, (p, kind) in enumerate(SLOTS_TOOLBOX, 1):
        K.anchor(f'Anchor_Slot_Toolbox_{i:02}', 'Tool_Toolbox_Metal', p, lanes if kind == 'long' else Matrix())
    upright = Matrix.Rotation(math.pi / 2, 4, 'X')    # item long axis pointing up
    for i, p in enumerate(SLOTS_BACKPACK, 1):
        K.anchor(f'Anchor_Slot_Backpack_{i:02}', 'Item_Backpack_Canvas', p, upright)
    for n in ('Item_Jerrycan_20L', 'Item_Canister_MotorOil_5L', 'Item_Canister_Coolant_5L', 'Tool_OilDrainPan'):
        K.anchor('Anchor_Spout_' + n, n, tuple(obj(n)['spout']), K.axis_frame(tuple(obj(n)['spout_axis'])))
    for piston, name in (('Part_Jack_Piston', 'Anchor_Jack_Pad'), ('Part_Jack_Piston_5T', 'Anchor_Jack_Pad_5T')):
        K.anchor(name, piston, (0, 0, hi(piston).z))


def colliders():
    for s in (10, 13, 17, 19):
        K.collider(f'Col_Tool_Socket_{s}mm', f'Tool_Socket_{s}mm')
    K.collider('Col_Tool_SparkPlugWrench', 'Tool_SparkPlugWrench')
    K.collider('Col_Tool_BottleJack_5T', 'Tool_BottleJack_5T')
    trolley = obj('Tool_FloorJack_Trolley')        # the frame only: a hull with the long handle would swallow picks
    K.collider('Col_Tool_FloorJack_Trolley', trolley.name, [v.co.copy() for v in trolley.data.vertices if v.co.y < .39], hull=True)
    for part in ('Part_Jack_Sleeve', 'Part_Jack_Sleeve_5T', 'Part_Jack_Piston_5T', 'Part_Jack_Arm_Trolley'):
        K.collider('Col_' + part[len('Part_'):], part)
    for o in list(bpy.data.collections[K.C06].objects):
        if o.name == 'Item_FootPump' or o.name.startswith('Item_Spare_'):
            K.collider('Col_' + o.name, o.name)


def run():
    bpy.context.view_layer.update()
    anchors()
    colliders()
    K.unwrap([o for c in (K.C07, K.C08) for o in list(bpy.data.collections[c].all_objects) if o.type == 'MESH'])
