"""Warm air over the wheat fields. Canvas sails, a clucking hen and her chicks."""
from math import sin,cos,pi,tau,atan2,floor
from mathutils import Matrix
from props import at,rx,ry,rz,Pose,sails
from rig import spline
from rivers import lake
from wildlife import gull,chimney,moth

I = Matrix.Identity(4)
IVORY, CREAM, CINNAMON = 'fff4dc','dfc9aa','cf8d51'
COMB, WATTLE, BEAK = 'e12215','b61913','ffa326'


def windmill(s):
    # The oak axle projects towards the camera from the socket in the painted wall.
    shaft = at(1205,941-268,88) @ ry(-.231) @ rx(.103) @ Matrix.Scale(235,4)
    local = (Matrix.Scale(.969,4) @ ry(-.225) @ rx(.116)).inverted()
    blade = s.rig.add('Four canvas sails',29.14,
        lambda t:shaft @ rz(-tau*t+.031*sin(2*tau*t-.34)) @ local)
    p = Pose()
    sails(p,0)
    # Canvas is lit from the rear through the linen weave.
    s.rig.mesh(s,blade,p,shadow=23,ao=.139)
    p = Pose()
    p.drum(shaft @ at(z=-.18),.096,.295,12,'392118')
    p.drum(shaft @ at(z=-.213),.122,.051,12,'e88f33m')
    s.rig.mesh(s,s.rig.add('Windmill - oak spindle',1,lambda t:I),p)


def hen(s,name,path,size,seconds,strides,delay=0,chick=0):
    # Roll onto one foot. The planted toe stays at the same world coordinate until lift-off.
    # Pause the gait at double support to peck for grain without sliding across the path.
    def walk(t):
        t = (t + delay)%1
        for start,end,offset in ((.05,.362,0),(.544,.894,.5)):
            if start<t<end:
                u = (t-start)/(end-start)
                ramp = .103
                if u<ramp: f = .5*u**2/ramp
                elif u>1-ramp: f = 1-ramp-.5*(1-u)**2/ramp
                else: f = u-ramp*.5
                return offset+.5*f/(1-ramp)
        return .5 if .362<=t<=.544 else 0
    def footstep(u):
        x,y = spline(path,u)
        before,after = spline(path,u-.003),spline(path,u+.003)
        yaw = -atan2(3.21*(after[1]-before[1]),after[0]-before[0])
        return at(x,941-y,212+(y-663)*3.21) @ rx(.302) @ ry(yaw) @ Matrix.Scale(size,4)
    def travel(t):
        u = walk(t)
        return footstep(u) @ rz(.026*sin(tau*strides*u))
    root = s.rig.add(name,seconds,travel)
    s.rig.contact(s,root,.909,.284)
    def peck(t):
        a = (t+delay)%1
        beat = 0
        for stop in (.413,.497,.934,.984):
            d = min(1,abs((a-stop+.5)%1-.5)/(.021 if chick else .024))
            beat += .5+.5*cos(d*pi)
        return beat
    def step(t):
        q = tau*walk(t)*strides
        return sin(q*2)**2
    def body(t):
        return at(0,.417+.017*step(t)-.047*peck(t)+.008*sin(tau*t*6),0) @ rz(-.293*peck(t))
    breast = s.rig.add(name+' - breast',seconds,body,root)
    p = Pose()
    p.bevel = .012
    back = 'ffb431' if chick==1 else 'eda94d' if chick else CREAM
    neck = 'ffe38b' if chick else IVORY
    p.box(I,(0,0,0),(.614,.452,.494),back)
    p.box(I,(.072,.061,0),(.515,.473,.431),neck)
    p.box(I,(-.033,.162,0),(.549,.207,.408),neck)
    for side in (-1,1):
        wing = at(-.074,.039,.221*side) @ rz(-.173)
        p.box(wing,(0,0,0),(.437,.293,.123),neck)
        p.box(wing,(-.101,-.073,0),(.315,.131,.126),back)
        if not chick:
            for j in range(3):
                p.box(wing,(-.173+.107*j,-.116+.035*j,.064*side),(.064,.052,.021),'b99978')
        else:
            p.box(wing,(-.111,.055,.064*side),(.138,.061,.021),'fff9d1')
        tail = at(-.262,.081,side*.116) @ rz(.697+side*.053)
        p.box(tail,(0,.079,0),(.163,.308,.162),back if chick else 'c19f7a')
        if not chick:
            p.box(tail,(-.017,.182,0),(.131,.304,.125),IVORY)
            p.box(tail,(-.045,.346,0),(.096,.093,.122),'eee3d2')
    s.rig.mesh(s,breast,p,ao=.127)

    def crane(t):
        tilt = peck(t)
        wiggle = .086*sin(strides*2*tau*walk(t))
        return at(.194,.485-.048*tilt+.031*step(t),0) @ ry(.289*sin(tau*4*t)*(1-tilt)) @ rz(wiggle-1.534*tilt)
    head = s.rig.add(name+' - beak',seconds,crane,root)
    p = Pose()
    p.bevel = .008
    p.box(I,(.129,.207,0),(.272,.381,.312),neck)
    p.box(I,(.173,.327,0),(.366,.335,.373),neck)
    p.box(I,(.141,.46,0),(.299,.146,.321),neck)
    p.box(I,(.424,.279,0),(.177,.083,.194),BEAK)
    p.box(I,(.399,.226,0),(.112,.027,.154),'e77a14')
    for side in (-1,1):
        p.box(I,(.259,.367,.19*side),(.063,.074,.016),'1e1522')
        p.box(I,(.268,.381,.201*side),(.021,.017,.007),'fffee9')
        p.box(I,(.221,.275,.189*side),(.076,.03,.014),CINNAMON)
    if not chick:
        p.box(I,(.121,.548,0),(.288,.093,.112),WATTLE)
        for k in range(3):
            p.box(I,(.022+k*.104,.587,0),(.079,.118+.039*(k%2),.098),COMB)
        p.box(I,(.353,.15,0),(.094,.147,.147),WATTLE)
        p.box(I,(.383,.118,0),(.074,.103,.131),COMB)
    s.rig.mesh(s,head,p,ao=.136)

    for side in (-1,1):
        def stride(t):
            offset = 0 if side==1 else .5
            q = walk(t)*strides+offset
            pivot = (floor(q)+.261-offset)/strides
            stride = min(1,max(0,(q-floor(q)-.526)/.474))
            blend = stride*stride*(3-2*stride)
            a = footstep(pivot) @ at(0,0,side*.116)
            b = footstep(pivot+1/strides) @ at(0,0,side*.116)
            return a.lerp(b,blend) @ at(0,.088*sin(pi*stride),0) @ rz(-.246*sin(pi*stride))
        leg = s.rig.add(name+' - leg '+str(side),seconds,stride)
        p = Pose()
        p.box(I,(0,.151,0),(.056,.313,.059),'ee8c1f')
        for d in (-1,0,1):
            p.box(ry(d*.343),(.047,.021,0),(.174,.057,.032),BEAK)
        s.rig.mesh(s,leg,p)

def field(s):
    # Backlit heads bend in unison, followed by the shorter stems farther down the furrow.
    # Gaps correspond to the gate, lamp post, footpath and rails in the background plate.
    sheaves = [
        (632,692,42),(652,696,53),(671,695,54),(696,695,56),(716,691,56),(737,693,64),
        (757,693,59),(778,692,58),(799,693,58),(819,692,63),(840,691,62),(861,685,61),
        (882,683,58),(905,680,56),(927,674,52),(949,664,50),
        (707,654,37),(734,653,38),(756,648,43),(779,640,35),(801,645,43),(828,641,43),
        (853,639,43),(878,640,49),(902,638,40),(927,639,44),(951,636,42),(975,628,35),
        (1286,661,39),(1308,663,40),(1328,665,42),(1348,665,37),(1472,675,60),
        (1493,679,64),(1514,677,63),(1535,669,60),(1559,664,66),(1583,654,64),
        (1479,628,47),(1505,621,40),(1530,617,44),(1556,615,46),(1585,611,38)]
    for i,(x,y,h) in enumerate(sheaves):
        def breeze(t):
            a = tau*t-.0189*x+.035*y
            return at(x,941-y,7+2.9*(y-500)) @ rz(-.038-.068*sin(a)-.022*sin(3*a+.411*i)) @ rx(.066+.06*sin(a*2))
        root = s.rig.add('Wheat '+str(i),6.2,breeze)
        p = Pose()
        for k in range(5):
            n = k+.619*i
            stem = at((k-2)*4.5,2*sin(34*n),k*1.751) @ rz(.111*cos(n*16))
            r = h*(.966+.127*sin(53*n))
            p.box(stem,(0,.346*r,0),(2.14,.74*r,2.18),'e99522')
            p.box(stem,(0,.691*r,0),(4.01,.287*r,4.1),'d97c0c')
            p.box(stem,(0,.862*r,0),(4,.17*r,4),['fda219','ffce44','ed8c0b','ffac1c'][k%4])
            p.box(stem,(0,.959*r,0),(2.3,.065*r,2.4),'ffeb79')
            p.box(stem @ at(0,.39*r,0) @ rz(.512 if k%2 else -.481),(0,.129*r,.086),(1.396,.303*r,1.594),'ea971c')
        s.rig.mesh(s,root,p)


def brook(s):
    # Use one mesh and carve the near promontory out of the water instead of overlapping.
    shore = [(-5,733),(71,722),(153,710),(198,702),(198.1,682),(262,678),
             (271,677),(271.1,608),(375,605),(462,600),(479,600),(479.1,632),(546,642),(572,644)]
    bank = [(-5,823),(34,812),(68,826),(106,820),(133,822),(151,840),(191,848),
        (230,824),(249,806),(281,797),(302,790),(330,795),(391,774),(416,749),
        (435,694),(489,676),(539,659),(551,645),(572,641)]
    holes = [
        [(265,606),(273,611),(274,625),(315,626),(322,645),(359,648),(366,666),(334,667),(269,679)],
        [(467,600),(465,614),(447,619),(440,631),(481,635),(481,598)],
        [(283,762),(309,749),(311,737),(347,734),(385,720),(438,698),(441,745),(369,789),(303,770)],
        [(47,754),(88,745),(121,747),(166,739),(231,731),(243,739),(145,756),(66,763)]]
    axis = [(-5,719),(245,669),(449,597),(572,617)]
    lake(s,shore,bank,holes,axis,'263947',step=4)


def construct(s):
    windmill(s)
    chimney(s,'Kitchen chimney',908,427,18,8.52,-61,'f6dcc0')
    brook(s)
    field(s)

    hen(s,'Hen',[(1037,850),(1032,831),(1072,811),(1128,800),(1167,803),
        (1171,818),(1143,835),(1096,850)],72,23.2,14)
    hen(s,'Saffron',[(990,845),(1013,832),(1071,826),(1121,825),
        (1139,838),(1117,851),(1058,864),(1009,863)],37,23.2,22,-.052,1)
    hen(s,'Marigold',[(1009,877),(1038,860),(1081,853),(1113,855),
        (1127,862),(1107,875),(1061,889),(1020,890)],32,23.2,20,-.126,2)

    path = [(741,588,-340,22,-.038),(837,625,-376,24,-.184),(954,689,-401,21,-.205),
            (1041,765,-373,19,.063),(1103,866,-347,19,.265),(1047,944,-296,22,.427),
            (886,984,-263,24,.276),(701,968,-255,23,.09),(576,887,-263,21,-.316),
            (495,741,-301,22,-.269),(537,651,-332,24,.18),(644,607,-332,25,.194)]
    for i,offset in enumerate([(0,0,0),(-5,15,2),(4,-11,-4)]):
        gull(s,'Swallow '+str(i),path,24.5,.025*i,offset,1-.085*i,4.76+.519*i,True)
    moth(s,'Cornflower blue',[(690,754,922,18,.161,.081),(705,731,956,21,.144,-.183),
            (743,739,874,18,.215,.232),(785,803,949,22,.148,.346),(747,813,942,22,.039,-.093),
            (678,834,973,23,-.063,.231),(630,794,958,19,-.17,.105),(636,761,944,23,.16,.19)],
         18.37,.593,.476,'3774ea','91edff')
