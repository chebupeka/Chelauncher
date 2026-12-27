"""Hand-keyed flight and banking. Distances are in camera pixels. +Y up, +Z near."""
from math import sin, cos, atan2, sqrt, pi, tau
from mathutils import Matrix
from props import at,rx,ry,rz,Pose,airship
from rig import spline,CLOUD

I = Matrix.Identity(4)


def flight(points,t):
    x,y,z,size,bank = spline(points,t)
    a = spline(points,t-.002)
    b = spline(points,t+.002)
    dx,dy,dz = [b[i]-a[i] for i in range(3)]
    pitch = atan2(dy,sqrt(dx*dx+dz*dz))
    return at(x,y,z) @ ry(atan2(-dz,dx)) @ rz(pitch) @ rx(bank) @ Matrix.Scale(size,4)


def gull(stage,name,controls,seconds,shift=0,offset=(0,0,0),scale=1,beat=5.5,dark=False):
    """The wing folds at the elbow on the upstroke. Stagger the two joints and glide between beats."""
    travel = lambda t: at(*offset) @ flight(controls,t+shift) @ Matrix.Scale(scale,4)
    root = stage.rig.add(name,seconds,travel)
    white,pearl,blue,tail = ('424252','826463','373649','2a2337') if dark else ('fffaf1','e9f2ff','8eabcd','314661')
    p = Pose()
    p.box(I,(.033,0,0),(.449,.165,.187),pearl)
    p.box(I,(.024,.039,0),(.431,.117,.198),white)
    p.box(I,(.22,.066,0),(.194,.165,.171),white)
    p.box(I,(.31,.044,0),(.107,.067,.135),pearl)
    p.box(I,(.394,.048,0),(.161,.052,.065),'ffb331')
    p.box(I,(.463,.029,0),(.031,.039,.065),'ca702d')
    for s in (-1,1):
        p.box(I,(.264,.09,s*.086),(.044,.045,.02),'252034')
        p.box(ry(s*.196) @ rz(.061),(-.308,.028,0),(.315,.045,.099),white)
        p.box(ry(s*.225) @ rz(.047),(-.449,.027,0),(.089,.035,.071),tail)
        p.box(I,(-.183,-.09,.046*s),(.102,.027,.036),'d48433')
    stage.rig.mesh(stage,root,p)

    def hinge(t,side,outer):
        phase = (t+shift*4.6)%1
        # Three consecutive strokes, one smaller correction, then a long quiet glide.
        amount = spline([(0.,),(.41,),(.92,),(1.,),(.76,),(.29,),(.038,),(0.,),(0.,),(.1,),(.35,),(.12,),(0.,),(0.,)],phase)[0]
        pulse = tau*7*phase
        shoulder = .173+.055*sin(tau*phase)+amount*(.59*cos(pulse)-.039)
        elbow = -.266-.077*sin(tau*phase)+amount*(.318*cos(pulse-.87)-.15)
        local = at(.013,.05,side*.071) @ rx(-side*shoulder)
        return local @ at(0,0,.487*side) @ rx(-side*elbow) if outer else local

    for side in (-1,1):
        for outer in (False,True):
            joint = stage.rig.add(name+(' - primary' if outer else ' - elbow')+str(side),beat,
                                  lambda t:hinge(t,side,outer),root)
            p = Pose()
            plane = rx(side*pi/2)
            if not outer:
                p.prism(plane,[(-.156,-.03),(.155,-.03),(.205,.324),(.136,.51),(-.131,.51)],.069,white)
                for j in range(4):
                    p.box(plane,(-.124,.068+j*.12,.008),(.111,.129,.072),pearl if j%2==0 else blue)
            else:
                p.prism(plane,[(-.142,-.021),(.145,-.021),(.084,.233),(-.21,.539),(-.235,.536)],.052,pearl)
                for j in range(6):
                    p.box(plane @ rz(.356),(-.124-j*.014,.041+.096*j,.005),
                          (.146-j*.013,.115,.056),blue if j<3 else tail)
                p.box(plane @ rz(.42),(-.044,.571,.016),(.064,.197,.038),tail)
            stage.rig.mesh(stage,joint,p)


def zeppelin(s):
    # A slow ascending arc. The return is behind the island and beyond the top border.
    path = [(911,759,-377,98,.005),(973,798,-396,95,-.013),(1041,821,-409,87,-.05),
            (1120,830,-435,76,-.022),(1247,819,-461,68,.004),(1366,802,-446,64,-.036),
            (1519,785,-442,57,-.012),(1694,799,-486,55,-.032),(1840,889,-505,50,.0),
            (1890,1135,-580,54,0),(1400,1164,-562,63,0),(820,1157,-519,64,0),
            (312,1100,-530,47,0),(-122,1073,-511,41,0),(-154,730,-412,52,0),
            (38,657,-373,57,-.042),(249,618,-364,65,-.035),(470,646,-351,70,-.012),
            (624,677,-363,85,.02),(776,704,-375,94,.01)]
    def path_pose(t):
        x,y,z,width,bank = spline(path,t)
        return at(x,y,z) @ ry(-.32+.086*sin(tau*t)) @ rz(bank+.039*sin(6*tau*t)) @ rx(-.18) @ Matrix.Scale(width,4)
    root = s.rig.add('Airmail',104,path_pose)
    p = Pose()
    airship(p,0,shell=True)
    s.rig.mesh(s,root,p)
    rotor = s.rig.add('Airmail - propeller',.81,lambda t: at(-.841) @ rx(tau*t),root)
    p = Pose()
    p.drum(ry(pi/2),.084,.093,10,'7b4a22')
    p.box(I,(-.061,0,0),(.028,.469,.056),'653c20')
    s.rig.mesh(s,rotor,p)


def cloud(s,name,x,y,z,size,speed,drift,offset):
    def control(t):
        a = tau*t + offset
        return at(x+drift*sin(a),y+9*cos(a*2),z) @ rx(.143) @ ry(-.304+.068*sin(a)) @ Matrix.Scale(size,4)
    root = s.rig.add(name,speed,control)
    p = Pose()
    for px,py,pz,w,h,d in [(0,0,0,3.8,.29,1.1),(.41,.19,.068,2.1,.39,.87),
                           (.36,.38,0,1.1,.52,.71),(.19,.62,0,.48,.21,.53),(-.54,.291,0,.43,.482,.68),
                           (-1.09,.19,0,.56,.27,.68),(-1.48,.13,.115,.39,.206,.69),(1.72,.1,0,1.13,.22,.77),
                           (.917,.326,.04,.48,.246,.78),(-.79,.084,.331,.78,.307,.76),
                           (.43,.12,.447,.933,.39,.64),(.18,.275,.472,.42,.393,.451)]:
        p.box(I,(px,py,pz),(w,h,d),'f4faff')
        for q in range(4):
            t = q*.25
            dist = t-.375
            u = px+dist*w
            v = py+h*.5
            z0 = pz+d*.5
            lift = s.rng.uniform(.016,.16)
            p.box(I,(u,v+lift*.28,z0-.087),(.26*w,lift,.23),'fff6ea')
            p.box(I,(u,v-.63*h,z0-.02),(.26*w,h*.91,s.rng.uniform(.07,.24)),'dceaff')
    s.rig.mesh(s,root,p,CLOUD)


def petals(s):
    # The return segment is hidden. Bring the small silhouettes out of the flowers,
    # sweep across the stone in the breeze and lose them in the cloud layer.
    for i,(start,drift,phase,seconds) in enumerate([(1463,149,.14,13.3),(1413,193,.47,15.2),
            (1492,98,.37,12.7),(1489,212,.73,15.9),(1434,234,.87,13.7),
            (1479,158,.28,14.4),(1535,99,.13,17.1),(1516,27,.56,10.6),
            (954,151,.37,14.8),(963,108,.15,18.3),(926,157,.67,12.9)]):
        def sail(t):
            t = (t+phase)%1
            r = t/.921
            a = tau*(r*2.41 + i*.34)
            y = (660 if start>1000 else 620)-480*r+12*cos(a)
            x = start-drift*(r*.54+.46*r*r)+21*sin(a)
            z = 344+38*sin(a+1.6)+r*47
            weight = max(.001,min(1,r*11,(1-r)*9))
            return at(x,y,z) @ rz(.68*sin(a)) @ ry(a*1.52) @ rx(a*.971) @ Matrix.Scale(weight*(.66+.097*(i%4)),4)
        control = s.rig.add('Cherry blossom '+str(i),seconds,sail)
        p = Pose()
        p.prism(I,[(-4,1),(-1,-2.8),(2,-2.4),(4,.4),(1.6,2.77),(-1,2.77)],.84,'ff9fc4')
        p.prism(rx(.47),[(-4,1),(3,.54),(1.6,3.54),(-1.06,3.87)],.7,'ffe0ee')
        s.rig.mesh(s,control,p)


def gardens(s):
    # Head-on views turn into silhouettes over the darker rock. The return goes behind the temple.
    route = [(803,414,352,43,.27),(995,322,431,59,.017),(1194,294,436,61,-.34),
             (1409,326,400,52,-.216),(1576,411,307,47,-.42),(1630,515,155,42,-.75),
             (1560,536,-76,39,-.56),(1438,545,-290,35,.012),(1265,497,-380,32,.12),
             (1061,457,-366,29,.19),(849,465,-263,30,.05),(705,518,-124,32,.50),
             (625,535,42,37,.55),(660,486,226,39,.63)]
    gull(s,'Tern - lead',route,32)
    gull(s,'Tern - mate',route,32,-.022,(3,37,-11),.78,4.92)
    gull(s,'Tern - trailing',route,32,-.054,(5,-6,-17),.61,4.63)
    zeppelin(s)
    petals(s)
    cloud(s,'Cloud - near',1108,92,366,99,153,243,1.6)
    cloud(s,'Cloud - drifting',755,239,-382,55,134,148,1.1)
    cloud(s,'Cloud - high',1597,665,-602,42,106,132,.45)


def duck(s,name,swim,seconds,size,delay=0,duckling=False):
    """Buoyant body, feathered tail, paired tucked wings and a neck that dips to feed."""
    def control(t):
        x,y,z,yaw = swim(t+delay)
        phase = tau*(t+delay)
        return at(x,y+1.17*sin(phase*11.0),z) @ ry(yaw) @ rx(.164+.039*cos(phase*15)) @ rz(.052*sin(phase*13)) @ Matrix.Scale(size,4)
    root = s.rig.add(name,seconds,control)
    s.rig.floats[root] = .37
    p = Pose()
    body = 'eeb556' if duckling else 'e6d7b8'
    chest = 'dab345' if duckling else 'ab4d27'
    back = 'b06c1b' if duckling else '765039'
    head = 'ffce61' if duckling else '166448'
    p.box(I,(0,.07,0),(.88,.348,.493), body)
    p.box(I,(.27,.14,0),(.45,.44,.536),chest)
    p.box(I,(-.071,.212,0),(.718,.236,.463),back)
    p.box(I @ rz(-.255),(-.443,.137,0),(.29,.144,.374),back if duckling else '433130')
    for side in (-1,1):
        p.box(rz(.061),(-.073,.176,side*.226),(.587,.214,.087),back if duckling else 'bea68a')
        p.box(rz(.047),(-.185,.14,side*.274),(.285,.061,.019),chest if duckling else '275477')
        p.box(rz(.047),(-.185,.184,side*.274),(.285,.028,.021),'ffebcd')
    s.rig.mesh(s,root,p)

    def tilt(t):
        spring = spline([(0.,),(.02,),(.14,),(.01,),(0.,),(-.53,),(-1.28,),(-.86,),(-.17,),(0.,),(.04,),(.07,)],t)[0]
        return at(.326,.26,0) @ ry(.34*sin(tau*t)) @ rz(spring)
    nod = s.rig.add(name+' - head',9.8 if duckling else 14.4,tilt,root)
    p = Pose()
    p.box(I,(0,.041,0),(.239,.155,.249),'fff4d5')
    p.box(I,(.021,.239,0),(.367,.356,.332),head)
    p.box(I,(.032,.388,0),(.27,.118,.275),head)
    p.box(I,(.272,.153,0),(.212,.086,.211),'ffab27')
    for side in (-1,1):
        p.box(I,(.118,.278,.169*side),(.059,.068,.015),'20171c')
        p.box(I,(.129,.292,.179*side),(.02,.022,.005),'fffeef')
    s.rig.mesh(s,nod,p)


def chimney(s,name,x,y,width,speed=6.4,drift=75,tint='bfaaa0'):
    # Each tuft drifts, rolls and thins on its own cycle. The return is invisible.
    for i in range(13):
        def rise(t):
            t = (t + i/13) % 1
            r = t/.942
            px = x+r**1.44*drift+(.25+r)*width*.36*sin(7*r+7.86*i)
            py = 941-y+width*5.15*r
            pz = 17+14*sin(i*7.31)
            size = max(.001,min(1,r*28,(1-r)*21))*(.36+1.01*r)*width
            return at(px,py,pz) @ ry(i*4.77+1.29*t) @ rz(.29*sin(t*4.96+i)) @ Matrix.Scale(size,4)
        control = s.rig.add(name+' '+str(i),speed,rise)
        p = Pose()
        p.box(I,(0,0,0),(1,.81,.974),tint)
        p.box(I,(.42,.195,.11),(.56,.44,.53),tint)
        s.rig.mesh(s,control,p,15)
        s.rig.phases[control] = i/13


def moth(s,name,path,duration,beat=.54,phase=0,glow='54d9fb',tips='cdfaff'):
    """Independently hinged forewings and hindwings, with a pause on each flower."""
    def glide(t):
        x,y,z,size,yaw,roll = spline(path,t+phase)
        return at(x,941-y,z) @ ry(yaw) @ rz(roll) @ rx(.177) @ Matrix.Scale(size,4)
    root = s.rig.add(name,duration,glide)
    p = Pose()
    p.box(I,(0,.02,0),(.106,.76,.101),'251c3b')
    for side in (-1,1):
        p.box(at(0,.35,0) @ rz(side*.47),(0,.164,0),(.027,.321,.032),tips+'+1')
    s.rig.mesh(s,root,p)
    color = ''.join('%02x'%round(int(glow[i:i+2],16)*.326) for i in (0,2,4))
    s.rig.light(s,root,1.87,color,.82)
    for side in (-1,1):
        for hi in (0,1):
            def flap(t):
                angle = .76+.59*cos(tau*(t+phase)-.49*hi)+.073*sin(2*tau*(t+phase))
                return ry(-side*angle) @ ry(pi if side<0 else 0)
            ctrl = s.rig.add(name+' - '+str(side)+'/'+str(hi),beat,flap,root)
            outline = ([(0,.084),(.235,-.105),(.649,.035),(.85,.355),(.85,.569),(.62,.589),(.214,.334)]
                       if hi else [(.021,-.085),(.345,-.53),(.582,-.436),(.648,-.209),(.549,-.054)])
            p = Pose()
            p.prism(I,outline,.026,'1b1b42')
            p.prism(I,[(.89*x,.84*y) for x,y in outline],.038,glow+'+1')
            p.prism(I,[(.65*x,.73*y) for x,y in outline],.047,tips+'+1')
            p.box(I,(.582 if hi else .33,.285 if hi else -.21,.009),(.112,.111,.063),tips+'+2')
            s.rig.mesh(s,ctrl,p)
