import bpy
from pathlib import Path
from mathutils import Vector

bpy.ops.object.select_all(action='SELECT')
bpy.ops.object.delete(use_global=False)
for material in bpy.data.materials:
    bpy.data.materials.remove(material)

def material(name, color, metallic=0.0, roughness=0.5, emission=0.0):
    mat = bpy.data.materials.new(name)
    mat.diffuse_color = (*color, 1)
    mat.use_nodes = True
    bsdf = mat.node_tree.nodes.get('Principled BSDF')
    bsdf.inputs['Base Color'].default_value = (*color, 1)
    bsdf.inputs['Metallic'].default_value = metallic
    bsdf.inputs['Roughness'].default_value = roughness
    if emission:
        bsdf.inputs['Emission Color'].default_value = (*color, 1)
        bsdf.inputs['Emission Strength'].default_value = emission
    return mat

graphite = material('Graphite | matte aluminium', (0.055, 0.052, 0.048), 0.62, 0.32)
edge = material('Edge | dark graphite', (0.022, 0.021, 0.02), 0.35, 0.3)
base_mat = material('Stand | graphite', (0.09, 0.085, 0.078), 0.72, 0.28)
screen_mat = material('Screen', (0.008, 0.012, 0.018), 0.0, 0.22, 0.12)

def cube(name, location, scale, mat, bevel=0.0, segments=3):
    bpy.ops.mesh.primitive_cube_add(size=1, location=location)
    obj = bpy.context.object
    obj.name = name
    obj.dimensions = scale
    bpy.ops.object.transform_apply(location=False, rotation=False, scale=True)
    obj.data.materials.append(mat)
    if bevel:
        modifier = obj.modifiers.new('Soft manufactured edges', 'BEVEL')
        modifier.width = bevel
        modifier.segments = segments
        modifier.affect = 'EDGES' if hasattr(modifier, 'affect') else None
        bpy.context.view_layer.objects.active = obj
        bpy.ops.object.modifier_apply(modifier=modifier.name)
        normal = obj.modifiers.new('Corner normals', 'WEIGHTED_NORMAL')
        bpy.ops.object.modifier_apply(modifier=normal.name)
    return obj

# Screen faces toward -Y; world up is +Z.
cube('Television | body', (0, 0, 1.65), (5.2, 0.24, 3.12), graphite, 0.12, 6)
cube('Bezel | inset', (0, -0.126, 1.68), (4.92, 0.035, 2.82), edge, 0.075, 5)
screen_mesh = bpy.data.meshes.new('Screen plane')
screen_mesh.from_pydata(
    [(-2.39, -0.148, 0.34), (2.39, -0.148, 0.34), (2.39, -0.148, 3.02), (-2.39, -0.148, 3.02)],
    [],
    [(0, 1, 2, 3)],
)
screen_mesh.materials.append(screen_mat)
uv_layer = screen_mesh.uv_layers.new(name='Screen UV')
for loop, uv in zip(uv_layer.data, [(0, 0), (1, 0), (1, 1), (0, 1)]):
    loop.uv = uv
screen = bpy.data.objects.new('Screen', screen_mesh)
bpy.context.collection.objects.link(screen)
# Small centered indicator, kept subtle and separate from the display surface.
indicator = material('Indicator | Sky', (0.48, 0.72, 1.0), 0.0, 0.3, 0.5)
bpy.ops.mesh.primitive_uv_sphere_add(segments=12, ring_count=8, radius=0.018, location=(0, -0.145, 0.095))
bpy.context.object.name = 'Power indicator'
bpy.context.object.data.materials.append(indicator)
# Minimal pedestal and weighted foot.
cube('Stand | neck', (0, 0.02, -0.06), (0.34, 0.2, 0.52), base_mat, 0.045, 4)
cube('Stand | foot', (0, -0.01, -0.34), (1.65, 0.68, 0.12), base_mat, 0.05, 5)

# Set a useful origin at the foot and center the model around it.
root = bpy.data.objects.new('Matte TV', None)
bpy.context.collection.objects.link(root)
for obj in list(bpy.context.scene.objects):
    if obj != root:
        obj.parent = root

bpy.ops.object.select_all(action='DESELECT')
for obj in bpy.context.scene.objects:
    obj.select_set(True)
bpy.context.view_layer.objects.active = root
bpy.ops.export_scene.gltf(filepath=str(Path(__file__).resolve().parents[1] / 'src/assets/tv.glb'), export_format='GLB', use_selection=True, export_apply=True, export_yup=True, export_texcoords=True, export_normals=True, export_materials='EXPORT', export_cameras=False, export_lights=False)
