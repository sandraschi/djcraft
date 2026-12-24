"""Renders the atlas of the skin "Warm Vintage (3D)" with Blender.

    blender -b -P tools/skin-art/warm_vintage_3d.py -- <output folder>

Writes one PNG per piece into <output folder>/pieces and the packed atlas.png next to it.
The regions are those of crates/djcraft-app/src/skin_vintage.rs, so the atlas is used with
the same `art` entry. Every piece is modelled here from numbers: no file is read.

Units: one Blender unit is 100 atlas pixels. Image x runs right, image y runs down; the
camera looks straight down, so world +Y is up in the image. Light comes from the top left.
"""

import math
import os
import struct
import sys
import zlib

import bpy
import numpy as np

S = 0.01  # Blender units per atlas pixel

WIDTH, HEIGHT = 1024, 640
REGIONS = {
    "disc": (0, 0, 384, 384),
    "overlay": (384, 0, 384, 384),
    "knob_body": (768, 0, 160, 160),
    "knob_pointer": (768, 160, 160, 160),
    "card": (0, 384, 256, 256),
    "pad_off": (256, 384, 80, 64),
    "pad_on": (336, 384, 80, 64),
    "pad_hover": (416, 384, 80, 64),
    "pad_pressed": (496, 384, 80, 64),
    "button_off": (256, 456, 72, 44),
    "button_on": (328, 456, 72, 44),
    "button_hover": (400, 456, 72, 44),
    "button_pressed": (472, 456, 72, 44),
    "fader_cap": (576, 384, 64, 40),
    "xf_cap": (640, 384, 40, 64),
    "fader_track": (688, 384, 24, 80),
    "xf_track": (576, 456, 80, 24),
}
# Pieces that DJCraft multiplies by a colour: they are stored without any colour of their own.
GREY = {"pad_off", "pad_on", "pad_hover", "pad_pressed", "button_on"}

WALNUT_DARK, WALNUT_LIGHT = 0x351E0C, 0x5A3517
BRASS, CREAM, BAKELITE, INK = 0xB08D4F, 0xEFE3CB, 0x3E2A1B, 0x1A110A


# ---------------------------------------------------------------- colour and files


def srgb(hex_colour):
    """0xRRGGBB as the three stored (sRGB) values in 0..1."""
    return [((hex_colour >> shift) & 0xFF) / 255.0 for shift in (16, 8, 0)]


def linear(hex_colour):
    """0xRRGGBB as scene-linear RGBA, which is what materials take."""
    out = []
    for v in srgb(hex_colour):
        out.append(v / 12.92 if v <= 0.04045 else ((v + 0.055) / 1.055) ** 2.4)
    return (*out, 1.0)


def write_png(path, rgba):
    """Writes an (h, w, 4) uint8 array as a PNG, top row first."""
    height, width, _ = rgba.shape
    raw = b"".join(b"\x00" + rgba[y].tobytes() for y in range(height))

    def chunk(tag, data):
        body = tag + data
        return struct.pack(">I", len(data)) + body + struct.pack(">I", zlib.crc32(body))

    header = struct.pack(">IIBBBBB", width, height, 8, 6, 0, 0, 0)
    with open(path, "wb") as out:
        out.write(b"\x89PNG\r\n\x1a\n")
        out.write(chunk(b"IHDR", header))
        out.write(chunk(b"IDAT", zlib.compress(raw, 9)))
        out.write(chunk(b"IEND", b""))


def read_png(path):
    """A rendered PNG as an (h, w, 4) float array in 0..1, top row first, straight alpha."""
    image = bpy.data.images.load(path)
    width, height = image.size
    pixels = np.empty(width * height * 4, dtype=np.float32)
    image.pixels.foreach_get(pixels)
    bpy.data.images.remove(image)
    return pixels.reshape(height, width, 4)[::-1]


# ---------------------------------------------------------------- scene


def new_scene(width, height, overhead=False):
    """An empty scene with camera and lights for a piece of `width` x `height` pixels."""
    bpy.ops.wm.read_factory_settings(use_empty=True)
    scene = bpy.context.scene
    render = scene.render
    render.engine = "CYCLES"
    scene.cycles.samples = 128
    try:
        scene.cycles.use_denoising = True
    except Exception:  # denoiser not built in
        pass
    render.film_transparent = True
    render.resolution_x, render.resolution_y = width, height
    render.resolution_percentage = 100
    render.image_settings.file_format = "PNG"
    render.image_settings.color_mode = "RGBA"
    render.image_settings.color_depth = "8"
    scene.view_settings.view_transform = "Standard"
    scene.view_settings.look = "None"

    world = bpy.data.worlds.new("world")
    scene.world = world
    try:
        world.use_nodes = True
    except Exception:
        pass
    nodes = world.node_tree.nodes
    nodes.clear()
    background = nodes.new("ShaderNodeBackground")
    # A turning piece must not carry a light direction: it is lit evenly from everywhere,
    # with no lamp, so nothing glares back into the camera either.
    background.inputs["Color"].default_value = (1.0, 1.0, 1.0, 1.0) if overhead else (1.0, 0.93, 0.84, 1.0)
    background.inputs["Strength"].default_value = 0.9 if overhead else 0.5
    output = nodes.new("ShaderNodeOutputWorld")
    world.node_tree.links.new(background.outputs["Background"], output.inputs["Surface"])

    camera_data = bpy.data.cameras.new("camera")
    camera_data.type = "ORTHO"
    camera_data.ortho_scale = max(width, height) * S
    camera = bpy.data.objects.new("camera", camera_data)
    camera.location = (0.0, 0.0, 10.0)
    scene.collection.objects.link(camera)
    scene.camera = camera

    if not overhead:
        key = bpy.data.lights.new("key", "AREA")
        key.energy = 700.0
        key.size = 5.0
        key.color = (1.0, 0.95, 0.88)
        lamp = bpy.data.objects.new("key", key)
        lamp.location = (-3.2, 4.8, 6.0)
        # Point the lamp at the piece.
        direction = -lamp.location.normalized()
        lamp.rotation_euler = direction.to_track_quat("-Z", "Y").to_euler()
        scene.collection.objects.link(lamp)
    return scene


def material(name, colour, metallic=0.0, roughness=0.5, glow=0.0, coat=0.0):
    """A plain surface. `colour` is 0xRRGGBB or a grey level in 0..1 (stored value)."""
    mat = bpy.data.materials.new(name)
    try:
        mat.use_nodes = True
    except Exception:
        pass
    tree = mat.node_tree
    tree.nodes.clear()
    shader = tree.nodes.new("ShaderNodeBsdfPrincipled")
    output = tree.nodes.new("ShaderNodeOutputMaterial")
    tree.links.new(shader.outputs["BSDF"], output.inputs["Surface"])
    if isinstance(colour, float):
        level = colour / 12.92 if colour <= 0.04045 else ((colour + 0.055) / 1.055) ** 2.4
        rgba = (level, level, level, 1.0)
    else:
        rgba = linear(colour)
    shader.inputs["Base Color"].default_value = rgba
    shader.inputs["Metallic"].default_value = metallic
    shader.inputs["Roughness"].default_value = roughness
    if glow > 0.0:
        shader.inputs["Emission Color"].default_value = (1.0, 1.0, 1.0, 1.0)
        shader.inputs["Emission Strength"].default_value = glow
    if coat > 0.0:
        shader.inputs["Coat Weight"].default_value = coat
        shader.inputs["Coat Roughness"].default_value = 0.12
    return mat


def wood_material():
    """Walnut: long bands along x, bent by noise, under a lacquer coat."""
    mat = material("walnut", WALNUT_DARK, roughness=0.38, coat=0.35)
    tree = mat.node_tree
    shader = next(n for n in tree.nodes if n.type == "BSDF_PRINCIPLED")
    coords = tree.nodes.new("ShaderNodeTexCoord")
    mapping = tree.nodes.new("ShaderNodeMapping")
    mapping.inputs["Scale"].default_value = (0.12, 0.8, 1.0)
    wave = tree.nodes.new("ShaderNodeTexWave")
    wave.wave_type = "BANDS"
    wave.bands_direction = "Y"
    wave.inputs["Scale"].default_value = 1.6
    wave.inputs["Distortion"].default_value = 7.0
    wave.inputs["Detail"].default_value = 2.0
    wave.inputs["Detail Scale"].default_value = 1.2
    ramp = tree.nodes.new("ShaderNodeValToRGB")
    ramp.color_ramp.elements[0].color = linear(WALNUT_DARK)
    ramp.color_ramp.elements[1].color = linear(WALNUT_LIGHT)
    tree.links.new(coords.outputs["Object"], mapping.inputs["Vector"])
    tree.links.new(mapping.outputs["Vector"], wave.inputs["Vector"])
    tree.links.new(wave.outputs["Fac"], ramp.inputs["Fac"])
    tree.links.new(ramp.outputs["Color"], shader.inputs["Base Color"])
    return mat


def vinyl_material():
    """A record: near black, with grooves as fine rings of lighter and darker black."""
    mat = material("vinyl", 0x0C0C0C, roughness=0.6)
    next(n for n in mat.node_tree.nodes if n.type == "BSDF_PRINCIPLED").inputs[
        "Specular IOR Level"
    ].default_value = 0.15
    tree = mat.node_tree
    shader = next(n for n in tree.nodes if n.type == "BSDF_PRINCIPLED")
    coords = tree.nodes.new("ShaderNodeTexCoord")
    wave = tree.nodes.new("ShaderNodeTexWave")
    wave.wave_type = "RINGS"
    wave.rings_direction = "Z"
    wave.inputs["Scale"].default_value = 13.0
    wave.inputs["Distortion"].default_value = 0.0
    ramp = tree.nodes.new("ShaderNodeValToRGB")
    ramp.color_ramp.elements[0].color = linear(0x020202)
    ramp.color_ramp.elements[1].color = linear(0x161616)
    tree.links.new(coords.outputs["Object"], wave.inputs["Vector"])
    tree.links.new(wave.outputs["Fac"], ramp.inputs["Fac"])
    tree.links.new(ramp.outputs["Color"], shader.inputs["Base Color"])
    return mat


# ---------------------------------------------------------------- geometry


def circle(radius, z, count=96, flutes=0, depth=0.0):
    """Points of a circle, counter-clockwise; `flutes` ripples of relative `depth`."""
    points = []
    for i in range(count):
        angle = 2.0 * math.pi * i / count
        r = radius * (1.0 - depth * (0.5 - 0.5 * math.cos(flutes * angle)))
        points.append((r * math.cos(angle) * S, r * math.sin(angle) * S, z * S))
    return points


def rounded(width, height, radius, inset, z, corner=8):
    """Points of a rounded rectangle shrunk by `inset` on every side, counter-clockwise."""
    half_w, half_h = width / 2.0 - inset, height / 2.0 - inset
    r = max(min(radius - inset, half_w, half_h), 0.05)
    points = []
    corners = [(1, 1, 0.0), (-1, 1, 90.0), (-1, -1, 180.0), (1, -1, 270.0)]
    for sign_x, sign_y, start in corners:
        cx, cy = sign_x * (half_w - r), sign_y * (half_h - r)
        for i in range(corner + 1):
            angle = math.radians(start + 90.0 * i / corner)
            points.append(((cx + r * math.cos(angle)) * S, (cy + r * math.sin(angle)) * S, z * S))
    return points


def loft(name, rings, materials, bands, cap=None):
    """A solid from outlines stacked bottom to top. `bands[i]` is the index into
    `materials` of the faces between ring i and ring i + 1; `cap` that of the lid."""
    count = len(rings[0])
    verts = [point for ring in rings for point in ring]
    faces, face_materials = [], []
    for level in range(len(rings) - 1):
        for i in range(count):
            a, b = level * count + i, level * count + (i + 1) % count
            faces.append((a, b, b + count, a + count))
            face_materials.append(bands[level])
    if cap is not None:
        top = rings[-1]
        centre = tuple(sum(p[axis] for p in top) / count for axis in range(3))
        verts.append(centre)
        base = (len(rings) - 1) * count
        for i in range(count):
            faces.append((len(verts) - 1, base + i, base + (i + 1) % count))
            face_materials.append(cap)
    mesh = bpy.data.meshes.new(name)
    mesh.from_pydata(verts, [], faces)
    for mat in materials:
        mesh.materials.append(mat)
    for polygon, index in zip(mesh.polygons, face_materials):
        polygon.material_index = index
        polygon.use_smooth = True
    mesh.update()
    try:
        mesh.set_sharp_from_angle(angle=math.radians(38))
    except Exception:
        pass
    obj = bpy.data.objects.new(name, mesh)
    bpy.context.scene.collection.objects.link(obj)
    return obj


def plate(name, corners, z, mat):
    """A flat four-cornered patch at height `z` (pixels), for printed marks."""
    mesh = bpy.data.meshes.new(name)
    mesh.from_pydata([(x * S, y * S, z * S) for x, y in corners], [], [(0, 1, 2, 3)])
    mesh.materials.append(mat)
    mesh.update()
    obj = bpy.data.objects.new(name, mesh)
    bpy.context.scene.collection.objects.link(obj)
    return obj


# ---------------------------------------------------------------- pieces


def knob_body():
    new_scene(160, 160)
    bakelite = material("bakelite", 0x4A3322, roughness=0.3)
    brass = material("brass", BRASS, metallic=1.0, roughness=0.22)
    cream = material("cream", CREAM, roughness=0.38, coat=0.3)
    # Fluted skirt, brass collar, domed cream top: all one turned shape.
    rings = [
        circle(78, 0, flutes=28, depth=0.07),
        circle(78, 12, flutes=28, depth=0.07),
        circle(73, 19, flutes=28, depth=0.05),
        circle(60, 21),
        circle(59, 26),
        circle(56, 29),
        circle(48, 29),
    ]
    bands = [0, 0, 0, 1, 1, 1]
    for step in range(1, 9):
        t = math.radians(86.0 * step / 8)
        rings.append(circle(48 * math.cos(t) + 0.4, 29 + 15 * math.sin(t)))
        bands.append(2)
    loft("knob", rings, [bakelite, brass, cream], bands, cap=2)


def disc():
    new_scene(384, 384, overhead=True)
    brass = material("brass", BRASS, metallic=1.0, roughness=0.3)
    cream = material("cream", 0xE3D7BF, roughness=0.6)
    ink = material("ink", INK, roughness=0.7)
    stripe = material("stripe", CREAM, roughness=0.6)
    print_ = material("print", 0x9C5A2E, roughness=0.6)
    radius = 189.0
    rings = [
        circle(radius, 0, 192),
        circle(radius, 5, 192),
        circle(radius - 2, 7, 192),
        circle(0.925 * radius + 1, 7, 192),
        circle(0.925 * radius, 5, 192),
        circle(0.42 * radius, 5, 192),
        circle(0.42 * radius - 1, 6.5, 192),
        circle(0.395 * radius + 1, 6.5, 192),
        circle(0.395 * radius, 5.5, 192),
    ]
    loft("disc", rings, [brass, vinyl_material(), cream], [0, 0, 0, 0, 1, 0, 0, 0], cap=2)
    # Strobe marks on the rim.
    for i in range(60):
        a0 = 2.0 * math.pi * (i - 0.2) / 60
        a1 = 2.0 * math.pi * (i + 0.2) / 60
        r0, r1 = 0.94 * radius, 0.972 * radius
        corners = [
            (r0 * math.cos(a0), r0 * math.sin(a0)),
            (r1 * math.cos(a0), r1 * math.sin(a0)),
            (r1 * math.cos(a1), r1 * math.sin(a1)),
            (r0 * math.cos(a1), r0 * math.sin(a1)),
        ]
        plate(f"mark{i}", corners, 7.2, ink)
    # The stripe points right (angle 0), as the vector set has it.
    half = 0.02 * radius
    plate(
        "stripe",
        [(0.46 * radius, -half), (0.90 * radius, -half), (0.90 * radius, half), (0.46 * radius, half)],
        5.4,
        stripe,
    )
    # Two printed rings on the label.
    for index, (at, width) in enumerate(((0.33, 0.006), (0.305, 0.003))):
        outer = circle((at + width) * radius, 5.75, 192)
        inner = circle((at - width) * radius, 5.75, 192)
        loft(f"print{index}", [outer, inner], [print_], [0])


def card():
    new_scene(256, 256)
    brass = material("brass", BRASS, metallic=1.0, roughness=0.28)
    shape = lambda inset, z: rounded(256, 256, 18, inset, z, corner=12)
    rings = [
        shape(2, 0),
        shape(2, 5),
        shape(3.2, 7.2),
        shape(5, 8),
        shape(8, 8),
        shape(8, 9.2),
        shape(12, 9.2),
        shape(12, 8),
        shape(15, 8),
    ]
    loft("card", rings, [wood_material(), brass], [0, 0, 0, 0, 1, 1, 1, 0], cap=0)


def pad(base, glow, sink=0.0):
    new_scene(80, 64)
    rim = material("rim", 0.80, roughness=0.35)
    seam = material("seam", 0.05, roughness=0.8)
    glass = material("glass", base, roughness=0.25, glow=glow)
    shape = lambda inset, z: rounded(80, 64, 13, inset, z)
    top = 9.5 - sink
    rings = [
        shape(2, 0),
        shape(2, 4),
        shape(3.2, 6),
        shape(5, 6),
        shape(5.6, 4.6),
        shape(6.6, 4.6),
        shape(8, top - 2.4),
        shape(12, top - 0.8),
        shape(20, top),
    ]
    loft("pad", rings, [rim, seam, glass], [0, 0, 0, 1, 1, 2, 2, 2], cap=2)


def button(body, rim_colour, glow=0.0, sink=0.0, grey=False):
    new_scene(72, 44)
    if grey:
        rim = material("rim", rim_colour, roughness=0.35)
    else:
        rim = material("rim", rim_colour, metallic=1.0, roughness=0.25)
    seam = material("seam", INK, roughness=0.8)
    key = material("key", body, roughness=0.42, glow=glow)
    shape = lambda inset, z: rounded(72, 44, 9, inset, z)
    top = 7.0 - sink
    rings = [
        shape(2, 0),
        shape(2, 3),
        shape(2.8, 4.6),
        shape(4.4, 4.6),
        shape(5.0, 3.6),
        shape(5.8, 3.6),
        shape(7.0, top - 1.6),
        shape(10.0, top - 0.4),
        shape(16.0, top),
    ]
    loft("button", rings, [rim, seam, key], [0, 0, 0, 1, 1, 2, 2, 2], cap=2)


def cap(width, height):
    """A fader cap whose travel runs along the shorter side of `width` x `height`."""
    new_scene(width, height)
    cream = material("cream", CREAM, roughness=0.4, coat=0.25)
    brass = material("brass", BRASS, metallic=1.0, roughness=0.25)
    shape = lambda inset, z: rounded(width, height, 7, inset, z)
    rings = [shape(2, 0), shape(2, 6), shape(3.4, 8.6), shape(6, 9.6)]
    loft("cap", rings, [cream], [0, 0, 0], cap=0)
    upright = height < width  # the channel fader: travel along image y
    across, along = (width, height) if upright else (height, width)

    def bar(offset, half, z, mat, name):
        a = across / 2.0 - 5.0
        if upright:
            corners = [(-a, offset - half), (a, offset - half), (a, offset + half), (-a, offset + half)]
        else:
            corners = [(offset - half, -a), (offset + half, -a), (offset + half, a), (offset - half, a)]
        rings = [
            [(x * S, y * S, 9.0 * S) for x, y in corners],
            [(x * S, y * S, z * S) for x, y in corners],
        ]
        loft(name, rings, [mat], [0], cap=0)

    bar(0.0, 1.8, 11.2, brass, "line")
    for index, offset in enumerate((5.5, 10.0, 14.5)):
        if offset + 1.0 < along / 2.0 - 4.0:
            bar(offset, 0.9, 10.6, cream, f"ridge{index}")
            bar(-offset, 0.9, 10.6, cream, f"ridge{index}b")


# ---------------------------------------------------------------- drawn pieces


def shade(width, height, fn):
    """Fills `width` x `height` from `fn(x, y) -> rgba arrays`, sampled 4 x 4 per pixel."""
    grid = 4
    xs = (np.arange(width * grid) + 0.5) / grid
    ys = (np.arange(height * grid) + 0.5) / grid
    x, y = np.meshgrid(xs, ys)
    rgba = np.stack(fn(x, y), axis=-1).astype(np.float32)
    rgba[..., :3] *= rgba[..., 3:4]
    rgba = rgba.reshape(height, grid, width, grid, 4).mean(axis=(1, 3))
    alpha = rgba[..., 3:4]
    rgba[..., :3] = np.where(alpha > 0, rgba[..., :3] / np.maximum(alpha, 1e-6), 0.0)
    return rgba


def round_box(x, y, w, h, inset, radius):
    qx = np.abs(x - w / 2.0) - (w / 2.0 - inset - radius)
    qy = np.abs(y - h / 2.0) - (h / 2.0 - inset - radius)
    outside = np.sqrt(np.maximum(qx, 0.0) ** 2 + np.maximum(qy, 0.0) ** 2)
    return outside + np.minimum(np.maximum(qx, qy), 0.0) - radius


def flat(colour, mask):
    r, g, b = srgb(colour)
    return [np.full(mask.shape, r), np.full(mask.shape, g), np.full(mask.shape, b), mask.astype(float)]


def knob_pointer(x, y):
    """A dark line on the cream top, pointing up; the same as in the vector set."""
    u, v = (x - 80.0) / 80.0, (y - 80.0) / 80.0
    nearest = np.clip(v, -0.52, -0.14)
    return flat(INK, np.sqrt(u * u + (v - nearest) ** 2) < 0.05)


def track(along, across, length, width):
    groove = 10.0
    d = round_box(across - (width - groove) / 2.0, along, groove, length, 1.0, 4.0)
    inside = d <= 0.0
    edge = inside & (d > -1.4) & (across > width / 2.0)
    r, g, b = srgb(0x0B0704)
    er, eg, eb = srgb(0x8F7340)
    return [
        np.where(edge, er, r),
        np.where(edge, eg, g),
        np.where(edge, eb, b),
        inside.astype(float),
    ]


def overlay(x, y):
    """Warm light across the grooves from the top left and its weaker echo opposite."""
    u, v = (x - 192.0) / 192.0, (y - 192.0) / 192.0
    r = np.sqrt(u * u + v * v)
    edge = np.clip(np.minimum((r - 0.43) / 0.05, (0.92 - r) / 0.05), 0.0, 1.0)
    towards = np.cos(np.arctan2(v, u) + 2.2)
    glint = np.abs(towards) ** 14 * np.where(towards > 0, 1.0, 0.55)
    alpha = 0.20 * glint * edge * ((r > 0.43) & (r < 0.92))
    one = np.ones_like(r)
    return [one, 0.93 * one, 0.80 * one, alpha]


# ---------------------------------------------------------------- main


RENDERED = {
    "knob_body": knob_body,
    "disc": disc,
    "card": card,
    "pad_off": lambda: pad(0.16, 0.0),
    "pad_hover": lambda: pad(0.27, 0.0),
    "pad_on": lambda: pad(0.70, 0.30),
    "pad_pressed": lambda: pad(0.55, 0.14, sink=2.0),
    "button_off": lambda: button(BAKELITE, BRASS),
    "button_hover": lambda: button(0x5A3E28, BRASS),
    "button_pressed": lambda: button(0x2A1C12, BRASS, sink=2.2),
    "button_on": lambda: button(0.72, 0.42, glow=0.22, grey=True),
    "fader_cap": lambda: cap(64, 40),
    "xf_cap": lambda: cap(40, 64),
}
DRAWN = {
    "knob_pointer": knob_pointer,
    "overlay": overlay,
    "fader_track": lambda x, y: track(y, x, 80.0, 24.0),
    "xf_track": lambda x, y: track(x, y, 80.0, 24.0),
}


def main():
    args = sys.argv[sys.argv.index("--") + 1 :] if "--" in sys.argv else []
    if not args:
        raise SystemExit("usage: blender -b -P warm_vintage_3d.py -- <output folder> [piece ...]")
    out = os.path.abspath(args[0])
    only = set(args[1:])
    pieces = os.path.join(out, "pieces")
    os.makedirs(pieces, exist_ok=True)

    for name, build in RENDERED.items():
        if only and name not in only:
            continue
        build()
        bpy.context.scene.render.filepath = os.path.join(pieces, name + ".png")
        bpy.ops.render.render(write_still=True)

    atlas = np.zeros((HEIGHT, WIDTH, 4), dtype=np.float32)
    for name, (left, top, width, height) in REGIONS.items():
        if name in DRAWN:
            piece = shade(width, height, DRAWN[name])
        else:
            path = os.path.join(pieces, name + ".png")
            if not os.path.exists(path):
                continue
            piece = read_png(path).copy()
        if name in GREY:
            level = piece[..., :3] @ np.array([0.2126, 0.7152, 0.0722], dtype=np.float32)
            piece[..., :3] = level[..., None]
        # Two clear pixels at every edge, so neighbours never bleed in when scaled.
        piece[:2], piece[-2:], piece[:, :2], piece[:, -2:] = 0.0, 0.0, 0.0, 0.0
        piece[piece[..., 3] <= 0.0] = 0.0
        atlas[top : top + height, left : left + width] = piece
    write_png(os.path.join(out, "atlas.png"), np.clip(atlas * 255.0 + 0.5, 0, 255).astype(np.uint8))
    print("ATLAS WRITTEN", os.path.join(out, "atlas.png"))


main()
