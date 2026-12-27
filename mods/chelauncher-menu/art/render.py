"""Blender 5, Cycles. Bake the animated props onto transparent grids in a single render.
Run with blender -b --factory-startup -t 6 --python-exit-code 1 -P art/render.py
Only the button kit and finishing effects ship as textures. See stage.py for live geometry.
"""
from pathlib import Path
import sys
import json
import bpy
from mathutils import Vector

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
sys.dont_write_bytecode = True
from props import ASSETS, Pose

OUTPUT = HERE.parent / "common/src/main/resources/assets/chelauncher_menu/textures/gui/motion"
PREVIEW = HERE.parents[2] / "artifacts/menu-lab/blender"
PREVIEW.mkdir(exist_ok=True, parents=True)
OUTPUT.mkdir(exist_ok=True, parents=True)


with (OUTPUT.parents[2] / "animation.json").open(encoding="utf-8") as file:
    SHEETS = ['controls', *json.load(file)['sheets']]


def linear(rgb):
    return tuple(((int(rgb[i:i+2], 16) / 255 + .055) / 1.055) ** 2.4 for i in (0, 2, 4))


def material(name):
    if name in bpy.data.materials:
        return bpy.data.materials[name]
    rgb = linear(name[:6])
    finish, _, opacity = name[6:].partition('@')
    m = bpy.data.materials.new(name)
    m.diffuse_color = (*rgb, 1)
    m.use_nodes = True
    shader = m.node_tree.nodes.get('Principled BSDF')
    shader.inputs['Base Color'].default_value = (*rgb, 1)
    shader.inputs['Metallic'].default_value = .46 if finish == 'm' else .04
    shader.inputs['Roughness'].default_value = .21 if finish == 'm' else .66
    if finish.startswith('+'):
        shader.inputs['Emission Color'].default_value = (*rgb, 1)
        shader.inputs['Emission Strength'].default_value = float(finish[1:])
    if opacity:
        nodes, links = m.node_tree.nodes, m.node_tree.links
        mix = nodes.new('ShaderNodeMixShader')
        links.new(nodes.new('ShaderNodeBsdfTransparent').outputs[0], mix.inputs[1])
        links.new(shader.outputs[0], mix.inputs[2])
        links.new(mix.outputs[0], nodes.get('Material Output').inputs[0])
        if opacity == 'halo':
            distance = nodes.new('ShaderNodeVectorMath')
            distance.operation = 'LENGTH'
            links.new(nodes.new('ShaderNodeTexCoord').outputs['Object'], distance.inputs[0])
            falloff = nodes.new('ShaderNodeMapRange')
            falloff.inputs['To Min'].default_value = 1
            falloff.inputs['To Max'].default_value = 0
            links.new(distance.outputs['Value'], falloff.inputs['Value'])
            power = nodes.new('ShaderNodeMath')
            power.operation = 'POWER'
            power.inputs[1].default_value = 3.2
            links.new(falloff.outputs[0], power.inputs[0])
            links.new(power.outputs[0], mix.inputs[0])
        else:
            mix.inputs[0].default_value = float(opacity)
    return m


def sun(label, direction, tint, power):
    lamp = bpy.data.lights.new(label, 'SUN')
    lamp.energy = power
    lamp.color = linear(tint)
    lamp.angle = .13
    obj = bpy.data.objects.new(label, lamp)
    obj.rotation_euler = (-Vector(direction)).to_track_quat('-Z', 'Y').to_euler()
    bpy.context.collection.objects.link(obj)


def render(name, proof):
    w, h, cols, rows, style, pose = ASSETS[name]
    bpy.ops.wm.read_factory_settings(use_empty=True)
    scene = bpy.context.scene
    scene.render.engine = 'CYCLES'
    scene.cycles.samples = 256 if name == 'glow' else (6 if proof else 20)
    if style == 'fx':
        scene.cycles.transparent_max_bounces = 12
    scene.cycles.use_denoising = not proof
    scene.cycles.denoiser = 'OPENIMAGEDENOISE'
    scene.cycles.max_bounces = 0 if style == 'fx' else 2
    scene.cycles.sample_clamp_indirect = 2
    scene.render.film_transparent = True
    scene.view_settings.view_transform = 'Standard'
    scene.world = bpy.data.worlds.new('Fill')
    scene.world.color = (.36,.38,.48)
    if style == 'ember':
        sun('Sunset', (-4, 5, 2), 'ffe2ad', 5.2)
        sun('Firelight', (2,-3, 5), 'ffab6d', 1.05)
        sun('Silhouette', (-4, 3,-4), 'ffbb52', 8)
        sun('Glint', (-7, 1, .2), 'fff1cd', 3.8)
    elif style == 'night':
        sun('Moonlight', (-3,5,2), '93cfff', 3)
        sun('Rim', (3,1,-1.5), '58ecff', 5)
        sun('Bounce', (2,-3,1), 'ffc490', 1)
    elif style == 'dusk':
        scene.world.color = (.09,.055,.085)
        sun('Eclipse', (2,4,-3), 'ff6e35', 7)
        sun('Rim', (-1,3,1), 'ffc589', 1.4)
    else:
        sun('Daylight', (3,5,1.8), 'ffedcb', 3.8)
        sun('Skylight', (-4,2,2), 'c5eaff', 2)
        sun('Edge', (3,3,-4), 'fff1a8', 3)
    count = cols*rows
    if proof:
        cols = rows = 1
        w, h = w*2, h*2
    camera = bpy.data.cameras.new("Orthographic")
    camera.type = 'ORTHO'
    camera.ortho_scale = max(cols * 2, rows * 2 * h / w)
    scene.camera = bpy.data.objects.new("Camera", camera)
    scene.camera.location.z = 8
    scene.collection.objects.link(scene.camera)
    scene.render.resolution_x = w * cols
    scene.render.resolution_y = h * rows
    scene.render.resolution_percentage = 100
    scene.render.image_settings.file_format = 'PNG'
    scene.render.image_settings.color_mode = 'RGBA'
    scene.render.image_settings.compression = 85
    scene.render.filepath = str((PREVIEW if proof or name not in SHEETS else OUTPUT) / (name + '.png'))
    for i in range(cols*rows):
        p = Pose()
        pose(p, i / count)
        if any(abs(v.x) > 1 - 2/w or abs(v.y) > (h-2)/w for v in p.xyz):
            raise RuntimeError(f'{name} crosses a cell boundary in pose {i}')
        mesh = bpy.data.meshes.new(f'{name}-{i:02}')
        mesh.from_pydata(p.xyz, [], p.faces)
        for key in p.materials:
            mesh.materials.append(material(key))
        mesh.polygons.foreach_set('material_index', p.indices)
        mesh.update()
        obj = bpy.data.objects.new(mesh.name, mesh)
        obj.location = (2 * (i % cols) + 1 - cols, (rows - 1 - 2 * (i // cols)) * h / w, 0)
        scene.collection.objects.link(obj)
        if p.bevel:
            mod = obj.modifiers.new('Edge highlights', 'BEVEL')
            mod.width = p.bevel
            mod.segments = 1
            mod.use_clamp_overlap = False
    if not proof:
        bpy.ops.wm.save_as_mainfile(filepath=str(PREVIEW / (name + '.blend')), compress=True)
    bpy.ops.render.render(write_still=True)
    print(f'Finished {name}', flush=True)


args = sys.argv[sys.argv.index('--')+1:] if '--' in sys.argv else []
for asset in (list(filter(lambda a: a != '--proof', args)) or SHEETS):
    render(asset, '--proof' in args)
