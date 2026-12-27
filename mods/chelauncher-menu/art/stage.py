"""Build the three-dimensional title scenes with Blender. +Y up, +Z toward the viewer.
Export a self-contained Cycles master and the indexed geometry with animation for the game.
"""
from pathlib import Path
from math import sin, cos, pi, tau, sqrt
from random import Random
import struct
import sys
import bpy
from mathutils import Vector, Matrix
from mathutils.bvhtree import BVHTree

HERE = Path(__file__).resolve().parent
sys.dont_write_bytecode = True
sys.path.insert(0, str(HERE))
from props import at, rx, ry, rz
import island
from rig import Rig, DIFFUSE
from studio import Studio

OUTPUT = HERE.parent / "common/src/main/resources/assets/chelauncher_menu/models"
PREVIEW = HERE.parents[2] / "artifacts/menu-lab/blender"
OUTPUT.mkdir(exist_ok=True, parents=True)
PREVIEW.mkdir(exist_ok=True, parents=True)

# The material values match stage.vert and stage.frag.
ROCK, LEAF, GOLD, LIGHT, NEAR, GRASS = range(6)
WATER, MAGIC, MILL, LAVA, LAKE = range(10,15)
FACES = [(0,3,2,1),(4,5,6,7),(0,1,5,4),(1,2,6,5),(2,3,7,6),(3,0,4,7)]
CORNERS = [(-1,-1,-1),(1,-1,-1),(1,1,-1),(-1,1,-1),
           (-1,-1,1),(1,-1,1),(1,1,1),(-1,1,1)]


def rgb(code):
    return tuple(int(code[i:i+2],16) for i in (0,2,4))


class Stage:
    def __init__(self, name):
        self.name = name
        self.rig = Rig()
        self.rng = Random(9348)
        self.matrix = Matrix.Identity(4)
        self.groups = {}
        self.flows = 0
        self.sun = Vector((.53, .72, .68)).normalized()
        self.color = (1.0,1.0,1.0)
        self.group(name)

    def group(self, name):
        self.points, self.faces, self.shades = self.groups.setdefault(name,([],[],[]))

    def solid(self, points, faces, color, kind=ROCK, transform=None):
        mat = self.matrix if transform is None else self.matrix @ transform
        base = len(self.points)
        self.points.extend(mat @ Vector(v) for v in points)
        for f in faces:
            self.faces.append(tuple(base+i for i in f))
            self.shades.append((color,kind,None))

    def box(self, x, y, z, w, h, d, color, kind=ROCK):
        corners = [(x+dx*w*.5,y+dy*h*.5,z+dz*d*.5) for dx,dy,dz in CORNERS]
        self.solid(corners, FACES, color, kind)

    def quad(self, points, color, kind, uvs):
        base = len(self.points)
        self.points.extend(self.matrix @ Vector(v) for v in points)
        self.faces.append((base,base+1,base+2,base+3))
        self.shades.append((color,kind,uvs))

    def waterfall(self, x, y, z, width, length, reach, kind=WATER, run=2.5):
        """Channel, free lip, outer sheet and both sidewalls. V stores particle travel time.
        Keep the UV continuous where the horizontal water starts its ballistic descent.
        """
        self.group('Flow - ' + str(kind) + ' @ ' + str(x))
        self.flows += 1
        phase = '%02x' % ((self.flows * 97) % 256)
        def section(u,t,side):
            fall = max(0,t)
            # Width contracts slightly as the current speeds up, then disperses in the mist.
            w = width*(.97-.21*min(1,fall*2.7)+.22*fall**3)
            across = (u-.5)*w
            speed = sqrt(reach**2 + (2*length*fall)**2)
            outward = (reach / speed, 2*length*fall / speed)
            thick = width*(.104 + .13/(1+fall*8))
            depth = side*thick*(.87+.072*cos(12*u)+.054*sin(21*u))
            position = (x+across,y-length*fall**2+outward[0]*depth,
                        z+reach*t+outward[1]*depth)
            return position,(u,t)
        ts = [-run/reach*(j/12) for j in range(12,0,-1)]+[j/64 for j in range(65)]
        for t0,t1 in zip(ts,ts[1:]):
            for side in (-1,1):
                for i in range(12):
                    u0,u1 = i/12,(i+1)/12
                    corners = [section(u0,t0,side),section(u0,t1,side),
                               section(u1,t1,side),section(u1,t0,side)]
                    verts,uvs = zip(*(corners if side==1 else corners[::-1]))
                    self.quad(verts,'b8fa'+phase,kind,uvs)
            for u in (0,1):
                corners = [section(u,t0,-1),section(u,t1,-1),section(u,t1,1),section(u,t0,1)]
                verts,uvs = zip(*corners)
                self.quad(verts,'8fcb'+phase,kind,uvs)

    def to_blender(self):
        bpy.ops.wm.read_factory_settings(use_empty=True)
        scene = bpy.context.scene
        camera = bpy.data.cameras.new("Menu camera")
        camera.type = 'ORTHO'
        camera.ortho_scale = 1672
        scene.camera = bpy.data.objects.new(camera.name,camera)
        scene.camera.location = (836,470.5,2200)
        camera.clip_end = 4500
        scene.collection.objects.link(scene.camera)
        scene.render.resolution_x, scene.render.resolution_y = 1672,941
        scene.render.resolution_percentage = 100
        studio = Studio(scene,self.name)
        for name,(points,faces,shades) in self.groups.items():
            if points:
                studio.group(name,points,faces,shades)
        self.rig.to_blender(scene)
        studio.finish()
        # Save the camera, frame and requested resolution together so F12 reproduces the still.
        pose = {'skyisland':81,'gears':106,'reactor':63,'twilight':102,'arcanum':78,
                'wasteland':199,'farm':69,'dungeon':66,'orbit':47}
        frame = next((int(a.split('=')[1]) for a in sys.argv if a.startswith('--frame=')),pose[self.name])
        scene.timeline_markers.new('Studio still', frame=frame)
        if '--fullhd' in sys.argv:
            scene.render.resolution_x, scene.render.resolution_y = 1920,1080
        scene.frame_set(frame)
        bpy.ops.wm.save_as_mainfile(filepath=str(PREVIEW/(self.name+'-stage.blend')),compress=True)
        if '--proof' in sys.argv:
            if '--draft' in sys.argv and '--fullhd' not in sys.argv:
                scene.render.resolution_percentage = 60
                scene.cycles.samples = 4
            scene.render.filepath = str(PREVIEW/(self.name+'-stage.png'))
            bpy.ops.render.render(write_still=True)

    def bake(self):
        points,faces,shades = [],[],[]
        for coords,polys,materials in self.groups.values():
            base = len(points)
            points += coords
            faces += [tuple(base+i for i in f) for f in polys]
            shades += materials
        solids = [f for f,mat in zip(faces,shades) if mat[1]<DIFFUSE]
        tree = BVHTree.FromPolygons(points,solids) if solids else None
        print(self.name, len(faces),'polygons. Baking sunlight and contact shadows...',flush=True)
        directions = [Vector((cos(tau*i/10),sin(tau*i/10),.3+.64*((i*7)%10)/10)).normalized()
                      for i in range(10)]
        # Trim buried faces, but retain edges exposed by the camera sweep and breezes.
        view_cone = [Vector((x,y,1)).normalized() for x,y in
                     ((-.057,-.019),(.057,.019),(-.057,.019),(.057,-.019),(0,0))]
        vertex = struct.Struct('<3f4B2f')
        data = bytearray()
        opaque,water,lake,lights = [],[],[],[]
        for face,(code,kind,coords) in zip(faces,shades):
            verts = [points[i] for i in face]
            a,b,c = verts[:3]
            normal = (b-a).cross(c-a).normalized()
            if normal.z<-.115 and coords is None:
                continue
            center = sum(verts,Vector())/len(verts)
            base = len(data)//vertex.size
            if coords is None:
                if self.name == "skyisland" and kind in (ROCK,NEAR) and normal.z > .06:
                    probes = [v.lerp(center,.025) + normal*.026 for v in verts] + [center+normal*.026]
                    if all(tree.ray_cast(probe,direction,18)[0] is not None
                           for probe in probes for direction in view_cone):
                        continue
                align = Vector((0,0,1)).rotation_difference(normal)
                rays = [align@direction for direction in directions]
                bright = max(0,normal.dot(self.sun))
                length = (verts[1]-verts[0]).length
                height = (verts[-1]-verts[0]).length
                tile = max(38, min(92,max(length,height)))
                tex = [(0,0),(length/tile,0),(length/tile,height/tile),(0,height/tile)]
                base_rgb = rgb(code)
                colors = []
                for v in verts:
                    origin = v.lerp(center,.072)+normal*.074
                    blocked = 0
                    for direction in rays:
                        hit = tree.ray_cast(origin,direction,30)[3]
                        if hit is not None:
                            blocked += (1-hit/30)
                    ao = max(.36, 1-.067*blocked)
                    sun = bright if bright and tree.ray_cast(origin,self.sun,1700)[0] is None else 0
                    edge = max(0,.35-normal.z)
                    ambient = (.714+.106*normal.y+.098*normal.z)*ao
                    # Blue skylight in the occluded areas, warm edge light on the ridges.
                    shade = (ambient*1.03+sun*.91+edge*.11, ambient*1.03+sun*.715+edge*.126,
                             ambient*1.11+sun*.50+edge*.179)
                    if self.name == "skyisland" and min(base_rgb)>148 and kind == ROCK:
                        # Bounce from the pale marble stairs reaches the portico.
                        shade = (shade[0]*.78+.362,shade[1]*.78+.32,shade[2]*.75+.313)
                    if kind==LIGHT:
                        shade = (1.32,1.3,1.27)
                    colors.append(tuple(max(0,min(255,round(value*shade[i]*self.color[i])))
                                        for i,value in enumerate(base_rgb)))
            elif DIFFUSE <= kind < WATER or LAKE < kind <= 18:
                tex = [(bone,parent) for bone,parent,shade in coords]
                colors = [tuple(round(c*shade) for c in rgb(code)) for bone,parent,shade in coords]
            else:
                tex = coords
                colors = [rgb(code)]*len(verts)
            for v,color,uv in zip(verts,colors,tex):
                data += vertex.pack(*v,*color,kind,*uv)
            indices = (lights if kind==16 else lake if kind==LAKE else water if WATER <= kind < LAKE
                       or kind in (15,20) else opaque)
            for i in range(1,len(face)-1):
                indices.extend((base,base+i,base+i+1))
        with (OUTPUT/(self.name+'.mesh')).open('wb') as stream:
            stream.write(struct.pack('<4sIIIIII',b'CM04',len(data)//vertex.size,len(opaque),len(water),len(lake),len(lights),len(self.rig.clips)))
            stream.write(data)
            for batch in (opaque,water,lake,lights):
                stream.write(struct.pack('<%dI'%len(batch),*batch))
            self.rig.write(stream)
        print('Exported',self.name, len(data)//vertex.size,'vertices',flush=True)


if __name__ == '__main__':
    args = sys.argv[sys.argv.index('--')+1:]
    for name in args:
        if name.startswith('--'):
            continue
        model = Stage(name)
        if name == 'skyisland':
            island.construct(model)
        else:
            import rivers
            rivers.construct(model)
        model.to_blender()
        if '--studio-only' not in args:
            model.bake()
