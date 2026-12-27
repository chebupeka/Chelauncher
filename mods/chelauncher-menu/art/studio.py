"""Cycles look development for the editable animation masters.

Images are packed into the file. The projection uses the same camera as the real-time
renderer. Materials use the same flow coordinates, including the accelerating free fall.
"""
from pathlib import Path
import bpy
from mathutils import Vector

ASSETS = Path(__file__).resolve().parents[1] / 'common/src/main/resources/assets/chelauncher_menu/textures/gui'
RIGS = {
    # Ambient fill, directional key with direction, colour and energy, rim.
    'skyisland': ('c4d5f4',(.53,.72,.68),'fff1cc',4.24,'fff3b7',2.4),
    'gears':     ('9b87a1',(-.81,.58,.48),'ffcd80',5.73,'ff8f3f',4.8),
    'reactor':   ('6696bc',(.66,.411,.5),'ffbd86',3.31,'21ecff',5.5),
    'arcanum':   ('866fb6',(-.57,.82,.39),'e1ccff',3.53,'b366ff',5.9),
    'orbit':     ('4b6196',(-.86,.493,.144),'daeaff',3.76,'368dff',5.3),
    'twilight':  ('556a96',(.67,.46,.53),'ff9e4c',3.94,'83ceff',4.2),
    'farm':      ('c2aa99',(-.76,.63,.36),'ffe4aa',5.42,'ffae3c',4.9),
    'wasteland': ('976065',(-.35,.86,.38),'ff9862',2.52,'ff6016',7.4),
    'dungeon':   ('575371',(-.71,.32,.49),'ffaf58',3.93,'ff720c',4.78),
}
KINDS = ['Masonry','Canopy','Gilding','Lantern','Basalt','Grass','Enamel','Alloy','Light',
         'Cloud','Spring','Arc','Race','Lava','Water','Vapour','Bloom','Contact','Flame',
         'Cloud bands','Ice belt','Horizon','Limb']


def linear(code):
    def channel(c):
        return c/12.92 if c<=.04045 else ((c+.055)/1.055)**2.4
    return tuple(channel(int(code[i:i+2],16)/255) for i in (0,2,4))


class Studio:
    def __init__(self,scene,name):
        self.scene,self.name = scene,name
        self.cache = {}
        self.plate = 'scenes/'+name
        self.collections = {}
        scene.world = bpy.data.worlds.new('Atmosphere')
        scene.view_settings.view_transform = 'Standard'
        scene.render.engine = 'CYCLES'
        scene.cycles.samples = 20
        scene.cycles.use_denoising = True
        scene.cycles.max_bounces = 3
        scene.cycles.transparent_max_bounces = 12
        scene.cycles.sample_clamp_indirect = 2.
        scene.render.film_transparent = False
        scene.render.image_settings.file_format = 'PNG'
        scene.render.filepath = '//frames/'+name+'-'
        sky,key,color,strength,rim,edge = RIGS[name]
        scene.world.color = linear(sky)
        self.sun('Key',key,color,strength)
        self.sun('Rim',(-key[0],.35,-.73),rim,edge)
        self.background()

    def link(self,obj,collection):
        if collection not in self.collections:
            folder = bpy.data.collections.new(collection)
            self.scene.collection.children.link(folder)
            self.collections[collection] = folder
        self.collections[collection].objects.link(obj)

    def sun(self,name,direction,code,strength):
        light = bpy.data.lights.new(name,'SUN')
        light.energy = strength
        light.angle = .075
        light.color = linear(code)
        lamp = bpy.data.objects.new(name,light)
        lamp.rotation_euler = (-Vector(direction)).to_track_quat('-Z','Y').to_euler()
        lamp.location = (836,470.5,1600)
        self.link(lamp,'Lights')

    def node(self,kind,x,y,label=''):
        n = self.tree.nodes.new('ShaderNode'+kind)
        n.location = (x,y)
        n.label = label
        return n

    def wire(self,socket,value):
        if isinstance(value,bpy.types.NodeSocket):
            self.tree.links.new(value,socket)
        else:
            socket.default_value = value

    def image(self,name,uv,x,y):
        path = str(ASSETS/(name+'.png'))
        tex = self.node('TexImage',x,y,name.split('/')[-1])
        tex.image = bpy.data.images.load(path,check_existing=True)
        if not tex.image.packed_file:
            tex.image.pack()
        self.wire(tex.inputs[0],uv)
        return tex.outputs['Color']

    def map(self,uv,scale,shift,rate,x,y):
        mapping = self.node('Mapping',x,y,'metres along current')
        self.wire(mapping.inputs['Vector'],uv)
        mapping.inputs['Scale'].default_value = (*scale,1)
        offset = mapping.inputs['Location']
        offset.default_value = (*shift,0)
        for i,v in enumerate(rate):
            if v:
                offset.driver_add('default_value',i).driver.expression = f'{shift[i]}+{v}*(frame-1)/30'
        return mapping.outputs[0]

    def mix(self,a,b,factor,x,y,mode='MIX'):
        op = self.node('MixRGB',x,y)
        op.blend_type = mode
        for socket,value in zip(op.inputs,[factor,a,b]):
            self.wire(socket,value)
        return op.outputs[0]

    def emit(self,rgb,strength=1):
        emission = self.node('Emission',640,200)
        self.wire(emission.inputs['Color'],rgb)
        self.wire(emission.inputs['Strength'],strength)
        return emission.outputs[0]

    def glass(self,source,alpha):
        clear = self.node('BsdfTransparent',607,-146)
        mix = self.node('MixShader',910,100)
        self.wire(mix.inputs[0],alpha)
        self.wire(mix.inputs[1],clear.outputs[0])
        self.wire(mix.inputs[2],source)
        return mix.outputs[0]

    def uv(self,name='Flow',y=200):
        n = self.node('UVMap',-1120,y)
        n.uv_map = name
        return n.outputs[0]

    def surface(self,color,shine=.65,metal=0,glow=0,bump=None):
        mat = self.node('BsdfPrincipled',548,260)
        self.wire(mat.inputs['Base Color'],color)
        self.wire(mat.inputs['Metallic'],metal)
        self.wire(mat.inputs['Roughness'],shine)
        if glow:
            self.wire(mat.inputs['Emission Color'],color)
            self.wire(mat.inputs['Emission Strength'],glow)
        if bump is not None:
            self.wire(mat.inputs['Normal'],bump)
        return mat.outputs[0]

    def flow(self,kind,color):
        uv = self.uv()
        plasma = kind==11 and self.name=='reactor'
        name = 'materials/'+('magma' if kind==13 else 'plasma' if plasma else 'flow')
        drift = .165 if kind==13 else .251 if plasma else .486
        phase = int(color[4:6],16)/255
        primary = self.map(uv,(.81 if plasma else .209,-.724),(phase,1-.724*phase),(0,drift*.724),-854,458)
        secondary = self.map(uv,(-.323,-1.188),(.875+phase,.67-1.188*phase),(0,drift*1.188),-832,-95)
        a = self.image(name,primary,-565,442)
        b = self.image(name,secondary,-554,0)
        front = self.mix(a,b,.48,-216,302,'ADD')
        if kind==13:
            return self.emit(front,1.79)
        if plasma:
            return self.glass(self.emit(front,2.1),.861)
        tint = {'arcanum':'3a398c','gears':'233958','skyisland':'2b5982'}[self.name]
        current = self.mix(front,(*linear(tint),1),.67,101,305,'ADD')
        fluid = self.surface(current,.196,.183,.66)
        if kind == 10:
            y = self.node('SeparateXYZ',-164,-192)
            self.wire(y.inputs[0],uv)
            fade = self.node('MapRange',127,-216,'Disperse into clouds')
            fade.inputs['From Min'].default_value = .729
            fade.inputs['From Max'].default_value = .999
            fade.inputs['To Min'].default_value = .952
            fade.inputs['To Max'].default_value = .0
            self.wire(fade.inputs[0],y.outputs['Y'])
            return self.glass(fluid,fade.outputs[0])
        return self.glass(fluid,.925)

    def water(self,color):
        uv = self.uv('Shore',420)
        current = self.map(uv,(3.89,-6.23),(0,1),(.007,.048),-852,480)
        height = self.image('materials/lake',current,-613,439)
        ripples = self.node('Bump',-241,521,'Wave facets')
        self.wire(ripples.inputs['Height'],height)
        ripples.inputs['Strength'].default_value = .73
        ripples.inputs['Distance'].default_value = 5.1
        direction = self.node('VectorMath',-178,147,'Perturb reflection')
        direction.operation = 'MULTIPLY'
        self.wire(direction.inputs[0],ripples.outputs[0])
        self.wire(direction.inputs[1],(.09,.074,0))
        reflected = self.node('VectorMath',53,145)
        reflected.operation = 'ADD'
        self.wire(reflected.inputs[0],self.uv('Mirror',-188))
        self.wire(reflected.inputs[1],direction.outputs[0])
        surface = self.image(self.plate,reflected.outputs[0],247,93)
        dye = self.mix(surface,color,.29,166,520)
        # Match the projected footprints of the three plunging currents in stage.frag.
        # The lake texture tears the foam into patches as the water passes through.
        impacts = {'gears':[(801,198,29,7.6),(1348,134,11,3.2)],
                   'arcanum':[(956,196,23,6.4)]}
        for index,(x,y,rx,ry) in enumerate(impacts.get(self.name,())):
            top = 1080+index*540
            local = self.map(uv,(1672/rx,941/ry),(-x/rx,-y/ry),(0,0),-917,top)
            radius = self.node('VectorMath',-675,top,'Spillway footprint')
            radius.operation = 'LENGTH'
            self.wire(radius.inputs[0],local)
            crest = self.node('Math',-461,top,'Wave erosion')
            crest.operation = 'SUBTRACT'
            self.wire(crest.inputs[0],radius.outputs['Value'])
            self.wire(crest.inputs[1],height)
            foam = self.node('MapRange',-204,top,'White water')
            self.wire(foam.inputs[0],crest.outputs[0])
            foam.inputs['From Min'].default_value = -.02
            foam.inputs['From Max'].default_value = .86
            foam.inputs['To Min'].default_value = .916
            foam.inputs['To Max'].default_value = 0.
            tint = (.46,.71,1.,1.) if self.name=='arcanum' else (.52,.84,.83,1.)
            dye = self.mix(dye,tint,foam.outputs[0],117,top,'ADD')
        if self.name in ('reactor','dungeon'):
            # These are wet paving stones. Retain the painted grating beneath the reflection.
            paving = self.image(self.plate,uv,-340,968)
            tint = .084 if self.name=='reactor' else .285
            dye = self.mix(paving,dye,tint,124,845,'ADD')
        edge = self.node('SeparateXYZ',297,-379,'Distance from the bank')
        self.wire(edge.inputs[0],self.uv(y=-410))
        if self.name in ('reactor','dungeon'):
            return self.glass(self.emit(dye),edge.outputs['Y'])
        return self.glass(self.surface(dye,.237,.17,.731,ripples.outputs[0]),edge.outputs['Y'])

    def shader(self,kind,code):
        color = (*linear(code),1.)
        if 10<=kind<=13:
            return self.flow(kind,code)
        if kind==14:
            return self.water(color)
        if kind==19:
            uv = self.map(self.uv(),(.916,-1),(.073,1),(0,0),-820,142)
            paint = self.image('materials/neptune',uv,-479,171)
            return self.surface(paint,.89,.0,.144)
        if kind==20:
            uv = self.map(self.uv(),(1,-1),(0,1),(0,0),-839,272)
            paint = self.image('materials/rings',uv,-449,152)
            blue = self.mix(paint,(*linear('338ded'),1.),.78,23,176,'ADD')
            return self.glass(self.emit(blue),blue)
        if kind==21:
            uv = self.map(self.uv(),(1,-1),(0,1),(0,0),-754,242)
            return self.emit(self.image(self.plate,uv,-391,215))
        if kind==22:
            falloff = self.node('SeparateXYZ',-758,146)
            self.wire(falloff.inputs[0],self.uv())
            fade = self.node('MapRange',-453,258)
            fade.inputs['From Max'].default_value = .54
            fade.inputs['To Min'].default_value = 1.
            fade.inputs['To Max'].default_value = 0.
            self.wire(fade.inputs[0],falloff.outputs[0])
            strength = self.node('Math',-113,231)
            strength.operation = 'POWER'
            self.wire(strength.inputs[0],fade.outputs[0])
            strength.inputs[1].default_value = 3.32
            return self.glass(self.emit(color),strength.outputs[0])
        if kind==9:
            return self.surface((*linear('b3d5ff'),1.),.92,.0,.969)
        if kind==15:
            return self.glass(self.emit(color),.233)
        if kind==8 and self.name=='farm' and code in ('f4c27a','ffe4b2','ffe7bb'):
            return self.surface(color,.76,.0,.237)
        if kind==8 and self.name=='gears':
            return self.emit(color,1.04)
        if kind==18:
            # Coal at the bottom, lighter sparks above. Keep the ironwork in front visible.
            pos = self.node('NewGeometry',-845,173)
            level = self.node('SeparateXYZ',-660,193)
            self.wire(level.inputs[0],pos.outputs['Position'])
            fade = self.node('MapRange',-389,162)
            fade.inputs['From Min'].default_value = 386.
            fade.inputs['From Max'].default_value = 467.
            fade.inputs['To Min'].default_value = 1.
            fade.inputs['To Max'].default_value = .03
            self.wire(fade.inputs[0],level.outputs['Y'])
            tip = (*linear('ff4611'),1.)
            bed = (*linear('ffd061' if code=='ffe061' else 'ff8425'),1.)
            fire = self.emit(self.mix(tip,bed,fade.outputs[0],-46,168),2.02)
            # Project the real bronze bars from the background over the bed of coals.
            uv = self.node('VectorMath',-619,-142,'Project grille')
            uv.operation = 'MULTIPLY'
            self.wire(uv.inputs[0],pos.outputs['Position'])
            self.wire(uv.inputs[1],(1/1672,1/941,0))
            grate = self.image(self.plate,uv.outputs[0],-394,-146)
            red = self.node('SeparateColor',-93,-215)
            self.wire(red.inputs[0],grate)
            amber = self.node('Math',116,-247,'Hot coals')
            amber.operation = 'GREATER_THAN'
            self.wire(amber.inputs[0],red.outputs[0])
            self.wire(amber.inputs[1],.464)
            east = self.node('MapRange',-233,-523,'Height of each rim')
            for n,val in [('From Min',1000),('From Max',1380),('To Min',419),('To Max',434)]:
                east.inputs[n].default_value = val
            self.wire(east.inputs[0],level.outputs['X'])
            above = self.node('Math',74,-536)
            above.operation = 'GREATER_THAN'
            self.wire(above.inputs[0],level.outputs['Y'])
            self.wire(above.inputs[1],east.outputs[0])
            mask = self.node('Math',358,-291,'Above rim or between bars')
            mask.operation = 'MAXIMUM'
            self.wire(mask.inputs[0],amber.outputs[0])
            self.wire(mask.inputs[1],above.outputs[0])
            return self.glass(fire,mask.outputs[0])
        if kind in (3,8):
            return self.emit(color,1.68 if kind==3 else 1.91)
        if kind in (2,7):
            return self.surface(color,.239,.49,.038)
        if kind in (0,1,4,5):
            pos = self.node('NewGeometry',-967,111)
            scale = self.node('VectorMath',-716,193)
            scale.operation = 'SCALE'
            self.wire(scale.inputs[0],pos.outputs['Position'])
            scale.inputs['Scale'].default_value = 1/74
            stone = self.image('materials/stone',scale.outputs[0],-465,159)
            stone.node.projection = 'BOX'
            tinted = self.mix(color,stone,.68,-147,163,'MULTIPLY')
            bounced = self.mix(tinted,color,.41,85,121,'ADD')
            return self.surface(bounced,glow=.138 if kind in (0,1) else 0)
        return self.surface(color)

    def material(self,kind,code):
        pair = (kind,code)
        if pair not in self.cache:
            mat = bpy.data.materials.new(f'{KINDS[kind]} / {code.upper()}')
            mat.use_nodes = True
            mat.diffuse_color = (*linear(code),1.)
            self.tree = mat.node_tree
            self.tree.nodes.clear()
            out = self.node('OutputMaterial',1200,201)
            self.wire(out.inputs['Surface'],self.shader(kind,code))
            if kind in (19,20,21):
                self.tree.nodes.active = next(n for n in self.tree.nodes if n.type=='TEX_IMAGE')
            self.cache[pair] = mat
        return self.cache[pair]

    def background(self):
        mesh = bpy.data.meshes.new('Distant landscape')
        mesh.from_pydata([(-1,-1,-2090),(1673,-1,-2090),(1673,942,-2090),(-1,942,-2090)],[],[(0,1,2,3)])
        mesh.materials.append(self.material(21,'000000'))
        uv = mesh.uv_layers.new(name='Flow')
        for i,v in enumerate(mesh.vertices):
            uv.data[i].uv = (v.co.x/1672,1-v.co.y/941)
        # Blender's solid textured view uses the active UV directly, without shader mappings.
        display = mesh.uv_layers.new(name='Preview')
        for i,v in enumerate(mesh.vertices):
            display.data[i].uv = (v.co.x/1672,v.co.y/941)
        mesh.uv_layers.active = display
        mesh.update()
        backdrop = bpy.data.objects.new(mesh.name,mesh)
        backdrop.visible_shadow = False
        backdrop.visible_diffuse = False
        backdrop.hide_select = True
        self.link(backdrop,'Landscape')

    def group(self,name,points,faces,shades):
        mesh = bpy.data.meshes.new(name)
        mesh.from_pydata(points,[],faces)
        slots = {}
        for code,kind,coords in shades:
            if (kind,code) not in slots:
                slots[kind,code] = len(mesh.materials)
                mesh.materials.append(self.material(kind,code))
        mesh.polygons.foreach_set('material_index',[slots[kind,code] for code,kind,_ in shades])
        kind = shades[0][1]
        if 10<=kind<=14 or kind>=19:
            uv = mesh.uv_layers.new(name='Flow')
            if kind==14:
                mesh.uv_layers.new(name='Shore')
                mesh.uv_layers.new(name='Mirror')
                uv,shore,mirror = (mesh.uv_layers[k] for k in ('Flow','Shore','Mirror'))
            for poly,shade in zip(mesh.polygons,shades):
                for i,coords in zip(poly.loop_indices,shade[2]):
                    uv.data[i].uv = coords
                    if kind==14:
                        pos = points[mesh.loops[i].vertex_index]
                        shore.data[i].uv = (pos.x/1672,pos.y/941)
                        origin = 941-coords[0]
                        y = origin+(origin-pos.y)*.865
                        mirror.data[i].uv = (pos.x/1672,y/941)
        if kind in (19,20,21):
            preview = mesh.uv_layers.new(name='Preview')
            for i,base in enumerate(mesh.uv_layers['Flow'].data):
                u,v = base.uv
                preview.data[i].uv = (.073+.916*u if kind==19 else u,1-v)
            mesh.uv_layers.active = preview
        mesh.update()
        obj = bpy.data.objects.new(name,mesh)
        if kind in (16,17):
            obj.hide_render = True
            obj.display_type = 'WIRE'
        if kind in (9,14,15,21,22):
            obj.visible_shadow = False
        if kind in (9,15,21,22):
            obj.visible_diffuse = False
        if kind in (16,17):
            group = 'Runtime helpers'
        elif 10<=kind<=14:
            group = 'Fluids'
        elif kind>=19:
            group = 'Orbit'
        elif kind<6:
            group = 'Landscape'
        else:
            group = 'Performers'
        self.link(obj,group)
        if group=='Runtime helpers':
            obj.hide_set(True)
        return obj

    def finish(self):
        if self.name=='skyisland':
            pivot = bpy.data.objects.new('Floating garden - pivot',None)
            self.link(pivot,'Animation controls')
            pivot.location = (1214,546,0)
            self.scene.view_layers[0].update()
            for group in ('Landscape','Fluids'):
                for obj in self.collections[group].objects:
                    if obj.name.startswith(('Temple','Floating','Flow')):
                        obj.parent = pivot
                        obj.matrix_parent_inverse = pivot.matrix_world.inverted()
            pivot.driver_add('location',1).driver.expression = '546+5.88*sin((frame-1)*.55/30)'
            pivot.driver_add('rotation_euler',1).driver.expression = '-.046*sin((frame-1)*.207/30)'
            pivot.driver_add('rotation_euler',0).driver.expression = '.011*sin((frame-1)*.316/30+.7)'
        for obj in list(self.scene.collection.objects):
            if obj.type=='EMPTY':
                self.scene.collection.objects.unlink(obj)
                self.link(obj,'Animation controls')
        for screen in bpy.data.screens:
            for area in screen.areas:
                if area.type == 'VIEW_3D':
                    view = area.spaces.active
                    view.clip_end = 20000
                    view.overlay.show_overlays = False
                    view.shading.color_type = 'TEXTURE'
                    view.region_3d.view_distance = 1700
                    view.region_3d.view_location = (836,470.5,0)
                    view.region_3d.view_perspective = 'CAMERA'
                    view.region_3d.view_camera_zoom = 11
        self.scene.frame_set(1)
