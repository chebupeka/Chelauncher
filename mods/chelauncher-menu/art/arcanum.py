"""Violet lake. Snowy owl, a rotating armillary sphere, a spring and lantern moths."""
from math import sin,cos,tau,pi
from mathutils import Matrix
from props import at,rx,ry,rz,Pose
from rig import spline
from rivers import lake
from wildlife import moth

I = Matrix.Identity(4)
IVORY, SHELL, SHADOW, INK = 'ede0ce','fbfaf4','ada1b2','3a2a3e'


def owl(s):
    # Root is just behind the broken edge of the stone cap. The toes hook over the lip.
    base = at(1551,941-752,360) @ ry(-.66) @ rx(.103) @ Matrix.Scale(104,4)
    claw = Pose()
    for side in (-1,1):
        claw.box(at(side*.14,.06,.021),(0,0,0),(.125,.175,.157),SHADOW)
        for k in (-1,0,1):
            claw.box(at(side*.127+.043*k,0,.165),(0,0,0),(.035,.056,.206),'d09554')
            claw.box(at(side*.127+.043*k,-.028,.261),(0,0,0),(.034,.071,.032),INK)
    s.rig.mesh(s,s.rig.add('Owl - talons',1,lambda t:base),claw,shadow=3,ao=.15)

    def inhale(t):
        breath = sin(t*tau)
        return base @ at(y=.013*breath) @ Matrix.Diagonal((1+.014*breath,1+.019*breath,1+.021*breath,1))
    body = s.rig.add('Owl - breathing',4.08,inhale)
    p = Pose()
    p.bevel = .0052
    p.box(I,(0,.398,0),(.577,.588,.493),IVORY)
    p.box(I,(0,.419,.072),(.512,.42,.454),SHELL)
    p.box(I,(0,.52,-.082),(.622,.42,.36),SHADOW)
    p.box(I,(0,.419,.285),(.293,.42,.082),IVORY)
    p.box(I,(0,.536,.309),(.291,.229,.077),SHELL)
    for n in range(3):
        for k in range(-1,2):
            x = k*.088 if n%2==0 else k*.086+.033
            if abs(x)>.115: continue
            p.box(I,(x,.254+n*.096,.331 if n<2 else .351),(.048,.019,.016),'826f76')
            p.box(I,(x,.236+n*.096,.331 if n<2 else .351),(.023,.018,.016),SHADOW)
    for side in (-1,1):
        for i in range(4):
            feather = at(side*(.281+i*.014),.495-i*.052,.133-i*.098) @ rx(.35)
            p.box(feather,(0,0,0),(.13,.41+.042*i,.128),['ede3d9','c3b9c9','a89bb0','80798f'][i])
            for j in range(2):
                p.box(feather,(.067*side,.052-.141*j,0),(.023,.037,.086),'59485e')
            p.box(feather,(0,-.183-.021*i,0),(.133,.047,.131),'fff3de')
        p.box(at(.101*side,.211,-.301) @ rx(-1.04),(0,0,-.052),(.18,.15,.485),'81738d')
    s.rig.mesh(s,body,p,shadow=4,ao=.197)

    def turn(t):
        yaw,tilt,pitch = spline([(-.18,-.087,.026),(-.21,-.087,.028),(-.17,-.094,.04),
            (.45,-.04,.01),(.65,.142,-.06),(.647,.142,-.07),(.65,.125,-.04),(.58,.039,.08),
            (.141,.012,.12),(.025,.01,.101),(-.24,.021,.041),(-.28,.001,.038)],t)
        return base @ at(0,.852+.012*sin(tau*t*4),.042) @ ry(yaw) @ rz(tilt) @ rx(pitch)
    head = s.rig.add('Owl - watching the bridge',16.32,turn)
    p = Pose()
    p.bevel = .003
    p.box(I,(0,0,0),(.663,.394,.57),IVORY)
    p.box(I,(0,.029,0),(.583,.477,.514),SHELL)
    p.box(I,(0,.226,-.038),(.465,.135,.365),'dfd5d9')
    p.box(I,(0,-.176,.059),(.504,.138,.451),SHADOW)
    p.box(I,(0,-.165,.154),(.439,.17,.346),IVORY)
    for side in (-1,1):
        face = at(.153*side,-.01,.26)
        p.drum(face,.193,.112,12,'847691')
        p.drum(face @ at(z=.041),.181,.104,12,'faf5f2')
        p.drum(face @ at(z=.102),.147,.036,10,'ded4d2')
        brow = face @ at(0,.114,.137) @ rz(side*.27)
        p.box(brow,(0,0,0),(.313,.05,.042),'fff7ea')
        for k in range(3):
            p.box(I,(side*(.097+k*.058),.208,.26),(.039,.035,.038),'675873')
    p.prism(at(0,-.072,.409),[(0,-.118),(.058,.034),(.032,.077),(-.033,.077),(-.058,.034)],.09,'f99d3e')
    p.box(I,(0,-.133,.466),(.04,.04,.031),'75432a')
    s.rig.mesh(s,head,p,shadow=4,ao=.149)

    def blink(t):
        f = min(.999,max(.014,min(abs(t-.18)*74,abs(t-.807)*48,abs(t-.841)*55)))
        return at(0,-.019,.387) @ Matrix.Diagonal((1,f,1,1))
    eyes = s.rig.add('Owl - eyelids',9.87,blink,head)
    p = Pose()
    for side in (-1,1):
        eye = at(side*.153)
        p.drum(eye,.121,.046,14,'30202f')
        p.drum(eye @ at(z=.026),.096,.031,14,'ffaf33+1')
        p.drum(eye @ at(.002,.003,.045),.068,.022,12,'160f29')
        p.box(eye,(-.024,.041,.063),(.038,.041,.016),'fff9d8+1.6')
    s.rig.mesh(s,eyes,p)


def armillary(s):
    def balance(t):
        return at(1216,941-56+5*cos(tau*t),114) @ Matrix.Scale(94,4)
    root = s.rig.add('Armillary - levitation',7.9,balance)
    spin = s.rig.add('Armillary - crown',13.5,lambda t:ry(t*tau),root)
    p = Pose()
    top,bottom = (0,.406,0),(0,-.394,0)
    for i in range(8):
        a,b = i*pi/4,(i+1)*pi/4
        u,v = (.188*cos(a),.067,.188*sin(a)),(.188*cos(b),.067,.188*sin(b))
        w,z = (.171*cos(a+.1),-.066,.171*sin(a+.1)),(.171*cos(b+.1),-.066,.171*sin(b+.1))
        p.solid(I,[top,u,v,w,z,bottom],[(0,2,1),(1,2,4,3),(3,4,5)],
                (['bb8eff+1','ecadff+1','f9e5ff+1','c675fa+1'][i%4],
                 ['c030da+1','7a3cef+1','e051ce+1'][i%3],
                 ['612ab5+1','903cfe+1','591ab0+1'][i%3]))
    s.rig.mesh(s,spin,p)
    s.rig.light(s,root,.965,"5c1f87",.38)
    for i in (0,1):
        radius = .871 if i==0 else .645
        def orbit(t):
            return rz((.226 if i==0 else -.28)+.11*sin(t*tau)) @ rx(1.34+.068*cos(t*tau)) @ rz((1 if i else -1)*tau*t)
        bone = s.rig.add('Armillary - ecliptic '+str(i),31 if i==0 else 21,orbit,root)
        p = Pose()
        p.rim(I,radius,radius-.015,.014,80,'ffca74+1')
        for n in range(4):
            support = rz(tau*n/4) @ at(radius-.008)
            p.box(support,(0,0,0),(.039,.039,.127),'ffe2b5+2')
            p.box(support,(0,0,0),(.077,.071,.071),'fbab42m')
            p.box(support,(0,0,0),(.174,.018,.02),'fff2d9+2')
        s.rig.mesh(s,bone,p)


def spring(s):
    spillway = at(970,941-497,15) @ ry(-.363) @ rx(.103)
    s.matrix = spillway
    # Continue through the shore fade and below the water plane.
    s.waterfall(0,0,0,34,255,64,11,run=35)
    p = Pose()
    p.box(spillway,(0,-3,-19),(57,17,34),'5d4c96')
    p.box(spillway,(0,8,-38),(64,34,8),'7465a9')
    p.box(spillway,(0,7,-31),(34,21,6),'282056')
    p.box(spillway,(0,17,-28),(43,3,7),'f1a94em')
    for side in (-1,1):
        pillar = spillway @ at(24*side)
        p.box(pillar,(0,3,-16),(11,19,46),'7357ab')
        p.box(pillar,(0,13,-16),(13,3,46),'998ddf')
        p.box(pillar,(0,7,5),(12,23,11),'5d4897')
        p.box(pillar,(0,17,5),(15,5,14),'ebad4cm')
        p.box(pillar,(0,24,5),(7,10,7),'e997ff+1')
        p.box(pillar,(0,30,5),(13,3,12),'ffc95fm')
    p.bevel = .85
    s.rig.mesh(s,s.rig.add('Fountain of stars',1,lambda t:I),p,shadow=4,ao=9)
    far = [(536,730),(681,728),(778,732),(879,735),(995,740),(1078,750),(1108,746)]
    near = [(536,728),(562,775),(600,778),(614,793),(621,816),(731,815),(743,830),(815,835),
            (859,815),(921,810),(943,821),(973,811),(1010,803),(1059,791),(1083,763),(1108,748)]
    lake(s,far,near,color='28184f',step=4)


def lanterns(s):
    for i,(x,y,delay,duration) in enumerate([(827,436,.47,57),(912,354,.21,51),
             (885,416,.66,53),(841,281,.18,43),(792,367,.23,42),(952,274,.37,45)]):
        def ascend(t):
            t = (t+delay)%1
            r = t/.921
            fade = max(.001,min(1,r*7,(1-r)*9))
            return at(x+147*r+16*sin(r*tau),941-y+279*r,-184) @ ry(5*r+i) @ rz(.089*cos(tau*r)) @ Matrix.Scale(fade*(.72+.17*cos(i*4.2)),4)
        control = s.rig.add('Wishing light '+str(i),duration,ascend)
        p = Pose()
        p.box(I,(0,1,0),(11,15,11),'e2762f+1')
        p.box(I,(0,-2,0),(9,9,12),'ffe799+1')
        p.box(I,(0,-2,0),(12,9,9),'ffd476+1')
        for side in (-1,1):
            p.box(I,(side*5,1,5),(1,15,1),'96431c')
            p.box(I,(side*5,1,-5),(1,15,1),'96431c')
        p.box(I,(0,-8,0),(8,2,8),'542342')
        p.box(I,(0,9,0),(10,2,10),'da512f+1')
        s.rig.mesh(s,control,p)
        s.rig.light(s,control,47,'b24b0f',8)


def construct(s):
    owl(s)
    armillary(s)
    lanterns(s)
    spring(s)
    moth(s,'Amethyst moth',[(1082,697,151,15,-.1,.16),(1104,681,161,19,-.37,.16),
        (1160,637,171,20,.26,.23),(1203,603,163,14,.36,-.083),(1236,612,153,16,-.19,-.25),
        (1267,643,175,18,-.34,-.23),(1226,679,181,21,.073,.27),(1178,697,179,19,-.24,.31),
        (1141,689,161,16,.21,.23)],19,.53,.2,'dc56ff','ffd7ff')
    moth(s,'Moon moth',[(336,778,520,25,.07,-.2),(357,781,529,21,.017,-.37),
        (418,727,510,17,-.41,.4),(523,657,467,21,.16,.37),(482,638,433,16,.24,-.1),
        (322,699,467,28,-.48,.21),(265,753,478,26,-.29,.19),(306,763,479,23,.4,-.17)],
        26,.72,.86,'6385ff','92f3ff')
