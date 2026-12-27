"""Blender rigid animation clips. Store local hinge and world motion separately so that
long flight paths keep smooth high-frequency wing motion at any monitor refresh rate.
"""
from mathutils import Matrix
from math import floor
import struct
import bpy
from props import Pose

SAMPLES = 256
DIFFUSE, METAL, EMISSIVE, CLOUD = range(6,10)


def chamfer(pose):
    """Retain the bevels from the Cycles models when exporting the game mesh."""
    import bmesh
    if not pose.bevel:
        return pose.xyz, pose.faces, pose.indices
    mesh = bmesh.new()
    verts = [mesh.verts.new(pt) for pt in pose.xyz]
    for face,mat in zip(pose.faces,pose.indices):
        mesh.faces.new([verts[j] for j in face]).material_index = mat
    mesh.normal_update()
    bmesh.ops.bevel(mesh,geom=list(mesh.edges),offset=pose.bevel,segments=1,profile=.5,
                    affect='EDGES',clamp_overlap=True,material=-1)
    concave = [f for f in mesh.faces if len(f.verts)>4 and any(not p.is_convex for p in f.loops)]
    if concave:
        bmesh.ops.triangulate(mesh,faces=concave)
    mesh.verts.index_update()
    points = [v.co.copy() for v in mesh.verts]
    faces = [tuple(v.index for v in f.verts) for f in mesh.faces]
    indices = [f.material_index for f in mesh.faces]
    mesh.free()
    return points, faces, indices


def ambient(xyz,faces,distance):
    """Trace local self occlusion once; lighting in the game still follows the moving normals."""
    from mathutils import Vector
    from mathutils.bvhtree import BVHTree
    from math import tau,cos,sin
    tree = BVHTree.FromPolygons(xyz,faces)
    hemi = [Vector((cos(tau*i/9),sin(tau*i/9),.43+.9*(3*i%7)/7)).normalized()
            for i in range(9)]
    for f in faces:
        a,b,c = [xyz[i] for i in f[:3]]
        n = (b-a).cross(c-a).normalized()
        q = Vector((0,0,1)).rotation_difference(n)
        rays = [q@r for r in hemi]
        center = sum((xyz[j] for j in f),Vector())/len(f)
        shade = []
        for j in f:
            origin = xyz[j].lerp(center,.065)+n*distance*.0023
            hits = [tree.ray_cast(origin,ray,distance)[3] for ray in rays]
            shade.append(1-.077*sum(1-hit/distance for hit in hits if hit is not None))
        yield shade


class Rig:
    def __init__(self):
        self.clips = []
        self.parents = {}
        self.shadows = {}
        self.phases = {}
        self.floats = {}

    def add(self, name, seconds, transform, parent=0):
        """The function is keyed on the half-open cycle [0,1). The next sample wraps exactly."""
        assert 0 < seconds <= 43200 and len(self.clips)<SAMPLES
        assert parent == 0 or self.clips[parent-1][3]==0
        samples = [transform(i/SAMPLES) for i in range(SAMPLES)]
        self.clips.append((name,seconds,samples,parent))
        return len(self.clips)

    def mesh(self, stage, bone, pose, material=None, shadow=0, ao=0):
        name,_,_,parent = self.clips[bone-1]
        stage.group(name)
        self.parents[name] = bone
        base = len(stage.points)
        self.shadows[bone] = shadow
        points,faces,indices = chamfer(pose)
        stage.points.extend(points)
        palette = list(pose.materials)
        bakes = ambient(points,faces,ao) if ao else None
        for i, face in enumerate(faces):
            code = palette[indices[i]]
            lighting = next(bakes) if bakes else [1]*len(face)
            kind = material if material is not None else (METAL if 'm' in code else
                                                       EMISSIVE if '+' in code else DIFFUSE)
            stage.faces.append(tuple(base+j for j in face))
            stage.shades.append((code[:6],kind,[(bone,parent,factor) for factor in lighting]))

    def light(self, stage, bone, radius, tint, z=0):
        """Forward scatter around an emitter. Billboard expansion is done in the camera plane."""
        name,_,_,parent = self.clips[bone-1]
        stage.group(name+' - light')
        self.parents[name+' - light'] = bone
        from mathutils import Vector
        stage.points.extend(Vector((x*radius,y*radius,z)) for x,y in ((-1,-1),(1,-1),(1,1),(-1,1)))
        stage.faces.append((0,1,2,3))
        stage.shades.append((tint,16,[(bone,parent,1)]*4))

    def contact(self, stage, bone, width, depth):
        """A contact shadow follows the feet. Its softness is set in the shadow pass."""
        name,_,_,parent = self.clips[bone-1]
        stage.group(name+' - footprint')
        self.parents[name+' - footprint'] = bone
        self.shadows[bone] = self.shadows.get(bone,0) or .001
        from mathutils import Vector
        stage.points.extend(Vector((x*width,y*depth,0)) for x,y in ((-1,-1),(1,-1),(1,1),(-1,1)))
        stage.faces.append((0,1,2,3))
        stage.shades.append(('000000',17,[(bone,parent,1)]*4))

    def write(self, stream):
        # A floating-point texture. The first row contains the time scale of each clip.
        # Each remaining triplet of rows holds the affine matrices, sampled at the frame time.
        metadata = bytearray(SAMPLES*16)
        for i,(_,duration,keys,parent) in enumerate(self.clips):
            struct.pack_into('<ffff',metadata,i*16,1/duration,self.shadows.get(i+1,0),
                             self.phases.get(i+1,0),self.floats.get(i+1,0))
        stream.write(metadata)
        for name,duration,keys,parent in self.clips:
            for row in range(3):
                stream.write(struct.pack('<%df'%(4*SAMPLES),*[x for m in keys for x in m[row]]))

    def to_blender(self, scene):
        scene.render.fps = 30
        scene.frame_end = round(min(180,max([8]+[clip[1] for clip in self.clips]))*30)
        handles = []
        for name,duration,keys,parent in self.clips:
            obj = bpy.data.objects.new('Control - '+name,None)
            obj.empty_display_size = .1
            if parent:
                obj.parent = handles[parent-1]
            scene.collection.objects.link(obj)
            handles.append(obj)
            obj.rotation_mode = 'QUATERNION'
            last = None
            for i, m in enumerate([*keys,keys[0]]):
                frame = 1+duration*30*i/SAMPLES
                pos,q,scale = m.decompose()
                if last is not None and q.dot(last)<0:
                    q.negate()
                last = q
                obj.location, obj.rotation_quaternion, obj.scale = pos,q,scale
                for field in ('location','rotation_quaternion','scale'):
                    obj.keyframe_insert(data_path=field,frame=frame)
            action = obj.animation_data.action
            for layer in action.layers:
                for strip in layer.strips:
                    for bag in strip.channelbags:
                        for curve in bag.fcurves:
                            curve.modifiers.new('CYCLES')
                            for key in curve.keyframe_points:
                                key.interpolation = 'LINEAR'
        for name,bone in self.parents.items():
            bpy.data.objects[name].parent = handles[bone-1]
        scene.frame_set(1)


def spline(points,t):
    """Periodic Catmull-Rom interpolation through the artist's 3D flight controls."""
    i = floor(t*len(points))
    f = t*len(points)-i
    a,b,c,d = [points[(i+off)%len(points)] for off in (-1,0,1,2)]
    return [v+.5*f*((w-u)+f*((2*u-5*v+4*w-x)+f*(3*(v-w)+x-u))) for u,v,w,x in zip(a,b,c,d)]


class MotionPose(Pose):
    """Retain the artist's original pivots, including nested changes of basis."""
    def __init__(self, keep=False):
        super().__init__()
        self.parts = []
        self.keep = keep
        self.transforms = []

    def solid(self, transform, points, faces, color):
        self.transforms.append(transform.copy())
        if self.keep:
            self.parts.append((transform,points,faces,color))


def articulate(stage, root, name, model, period, ao=0, shadow=0, phase=0):
    """Compile the same hand-posed subjects that Cycles renders into articulated game meshes.
    Cluster parts whose transforms relative to the bind pose agree, then check every key.
    No video frames or sprites are needed for the resulting flight or mechanical motion.
    """
    bind = MotionPose(True)
    model(bind,phase)
    keys = [bind.transforms]
    for index in range(1,SAMPLES):
        pose = MotionPose()
        model(pose,(phase+index/SAMPLES)%1)
        if len(pose.transforms)!=len(bind.parts):
            raise ValueError('Changing geometry in '+name)
        keys.append(pose.transforms)
    # Rigidly connected components have one shared transform over the whole cycle.
    groups = []
    for i, transform in enumerate(bind.transforms):
        inverse = transform.inverted()
        motion = [row[i]@inverse for row in keys]
        def close(a,b):
            return all(abs(f-g)<.00008 for v,w in zip(a,b) for f,g in zip(v,w))
        for sequence, geometry in groups:
            if close(motion[47],sequence[47]) and all(close(a,b) for a,b in zip(motion,sequence)):
                geometry.solid(*bind.parts[i])
                break
        else:
            geometry = Pose()
            geometry.bevel = bind.bevel
            geometry.solid(*bind.parts[i])
            groups.append((motion,geometry))
    for i,(motion,geometry) in enumerate(groups):
        segment = stage.rig.add(name+' - '+str(i),period,lambda t:motion[round(t*SAMPLES)],root)
        stage.rig.mesh(stage,segment,geometry,shadow=shadow,ao=ao)
