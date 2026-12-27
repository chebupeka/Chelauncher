"""Orbital survey. A textured globe, icy rings, equatorial mount and a tracking dish."""
from math import sin,cos,tau,pi,sqrt
from mathutils import Matrix,Vector
from props import at,rx,ry,rz,Pose,satellite
from rig import articulate,spline
from reactor import pipe

I = Matrix.Identity(4)
PLANET,ICE,OBSERVATORY,ATMOSPHERE = (19,20,21,22)
STEEL,WHITE,INK,GOLD = '667ca3m','e7ecff','18253f','ecaa49m'
CX,CY,CZ,RADIUS = 1444,713,-1149,466


def globe(s):
    # The disc and the rings are in the same 3D space. The opaque planet hides the
    # rear arc and casts a shadow, while the near arc can catch the blue skylight.
    equator = at(CX,CY,CZ) @ rz(.104) @ rx(.187)
    control = s.rig.add('Gas giant - sidereal rotation',396,lambda t:
        equator @ ry(-1.543+tau*t) @ Matrix.Scale(RADIUS,4))
    name = 'Cobalt - cloud bands'
    s.rig.parents[name] = control
    s.group(name)
    s.matrix = I
    def cell(i,j):
        u,v = i/176,j/88
        a,b = tau*u,pi*(.5-v)
        return (sin(a)*cos(b),sin(b),cos(a)*cos(b)),(u,v)
    for i in range(176):
        for j in range(88):
            points,uvs = zip(cell(i,j),cell(i,j+1),cell(i+1,j+1),cell(i+1,j))
            s.quad(points,'%02x82f3'%control,PLANET,uvs)

    rings = [(581,602,0,.063,.76),(611,637,.07,.224,.98),(639,659,.223,.37,.73),
             (663,714,.39,.61,1),(718,751,.621,.784,.85),(759,791,.802,.924,.61),
             (798,802,.954,.977,.57)]
    for i,(r0,r1,start,end,opacity) in enumerate(rings):
        name = 'Ice belt '+str(i)
        speed = 136*(r0/625)**1.5
        control = s.rig.add(name+' - orbit',speed,lambda t:equator @ ry(i*1.17+tau*t))
        s.group(name)
        s.rig.parents[name] = control
        def icy(j,r,v):
            u = j/288
            return (sin(u*tau)*r,0,cos(u*tau)*r),(u*8,v)
        for j in range(288):
            points,uvs = zip(icy(j,r0,start),icy(j,r1,end),icy(j+1,r1,end),icy(j+1,r0,start))
            s.quad(points,'%02x%02xf9'%(control,round(255*opacity)),ICE,uvs)
    # Scattering is strongest on the sun-facing limb and dissipates outside the atmosphere.
    s.group('Blue airglow')
    def edge(j,r,falloff):
        theta = j*tau/288
        return (CX+r*cos(theta),CY+r*sin(theta),-2039),(falloff,.5-.5*cos(theta))
    for j in range(288):
        points,uvs = zip(edge(j,464,0),edge(j,554,1),edge(j+1,554,1),edge(j+1,464,0))
        s.quad(points,'168ffa',ATMOSPHERE,uvs)

    # Short silhouettes of individual ice fragments drift on the outer edge.
    for i,(orbit,count,scale) in enumerate([(614,73,1.51),(701,89,2.1),(796,103,1.521),(807,45,1.015)]):
        belt = s.rig.add('Companions '+str(i),136*(orbit/625)**1.5,lambda t:equator @ ry(tau*t))
        p = Pose()
        for j in range(count):
            theta = tau*(j+.414*sin(j*1.287+i))/count
            r = orbit+3.46*sin(j*4.73)
            pt = ry(theta) @ at(0,.614+1.385*cos(theta*27),r) @ rz(j*.33)
            q = scale*(.803+.334*cos(j*2.821))
            p.box(pt,(0,0,0),(1.39*q,q,q),['74cbff+1','80b6e4','a2c6e8'][j%3])
        s.rig.mesh(s,belt,p)


def silhouette(s):
    # Depth holdout for the observatory. Trace only the skyline. The telescope, the
    # dishes and the probe are all independent foreground objects.
    line = [(600,711),(670,701),(704,625),(723,605),(749,602),(774,598),(800,593),
        (824,586),(858,581),(873,579),(874,555),(888,554),(888.1,540),(949,537),
        (949.1,528),(957,525),(957.1,514),(983,512),(1006,515),(1007,526),(1016,529),
        (1017,538),(1034,539),(1035,530),(1041,530),(1041.1,492),(1064,490),
        (1064.1,483),(1110,480),(1114,485),(1135,486),(1136,449),(1136.1,412),
        (1141,391),(1153,368),(1163,354),(1179,337),(1196,322),(1213,312),(1230,306),
        (1230.1,298),(1281,291),(1300,293),(1321,300),(1343,309),(1366,322),(1377,332),
        (1391,350),(1406,373),(1416,393),(1424,413),(1427,439),(1433,443),(1433.1,453),
        (1429+5,474),(1442,474),(1443,470),(1464,469),(1471,475),(1485,476),(1486,452),
        (1493,450),(1494,401),(1498,397),(1499,374),(1502,371),(1502.1,319),(1504,319),
        (1505,371),(1510,376),(1511,397),(1517,401),(1518,416),(1518.1,452),(1526,453),
        (1526.1,481),(1541,484),(1542,496),(1596,492),(1596.1,502),(1621,504),
        (1622,534),(1646,535),(1646.1,547),(1673,547)]
    s.group('Observatory - skyline')
    s.matrix = I
    for (x,y),(u,v) in zip(line,line[1:]):
        s.quad([(x,941-y,-215),(x,-1,-215),(u,-1,-215),(u,941-v,-215)],'000000',OBSERVATORY,
               [(x/1672,y/941),(x/1672,1.001),(u/1672,1.001),(u/1672,v/941)])


def radio(s):
    # Three struts meet at the feed. Keep the yoke attached to the same fixed azimuth pivot.
    yoke = s.rig.add('Azimuth drive',31.4,lambda t:
        at(981,941-503,17) @ ry(-.262+.216*sin(t*tau+.4)))
    p = Pose()
    p.bevel = .61
    p.drum(rx(pi/2) @ at(z=6),25,13,16,INK)
    p.drum(rx(pi/2) @ at(z=2),26,5,16,STEEL)
    p.box(I,(0,7,0),(31,24,27),STEEL)
    p.drum(at(z=16),10,8,12,INK)
    p.drum(at(z=21),7,3,12,'93abcdm')
    p.drum(at(z=23),3,3,8,GOLD)
    s.rig.mesh(s,yoke,p,ao=6)
    dish = s.rig.add('Elevation drive',26.71,lambda t:
        rz(.517+.103*cos(tau*t+.7)) @ rx(-1.22+.096*sin(t*tau)),yoke)
    p = Pose()
    p.bevel = .19
    p.drum(at(z=18),12,38,10,INK)
    p.drum(at(z=31),23,9,16,STEEL)
    p.drum(at(z=36),32,8,20,INK)
    p.drum(at(z=40),24,6,24,WHITE)
    for i in range(7):
        a,b = 17+8*i,25+8*i
        z1,z2 = 42+a*a*.00332,42+b*b*.00332
        # The reflector is built of recessed segmented panels over a steel shell.
        for j in range(24):
            m = rz(tau*j/24)
            points = [(r*cos(theta),r*sin(theta),z+dz)
                for dz in (-6,0) for r,theta,z in ((a,-.13,z1),(b,-.13,z2),(b,.13,z2),(a,.13,z1))]
            cap = ('d1e2fc','c0d0e6','cbd8f3')[j%3]
            p.solid(m,points,[(3,2,1,0),(4,5,6,7),(0,1,5,4),(1,2,6,5),(2,3,7,6),(3,0,4,7)],
                    ['3b4668m',cap,STEEL,STEEL,STEEL,STEEL])
        if i in (0,3,6):
            p.rim(at(z=z2-1),b+.68,b-1.6,4.2,24,WHITE)
    for i in range(12):
        m = rz(i*tau/12)
        pipe(p,m@Vector((14,0,32)),m@Vector((67,0,50)),1.9,'55688bm')
        if not i%4:
            pipe(p,m@Vector((57,0,52)),(0,0,102),1.51,INK)
            p.box(m,(57,0,53),(6.1,4,5),STEEL)
    p.drum(at(z=75),2.6,58,8,STEEL)
    p.drum(at(z=100),9,13,8,INK)
    p.drum(at(z=106),9.2,6,8,WHITE)
    p.drum(at(z=110),5,4,8,GOLD)
    p.drum(at(z=113),2,3,8,'ff9258+1')
    s.rig.mesh(s,dish,p,ao=6)


def refractor(s):
    base = s.rig.add('Equatorial mount',1,lambda t:at(1250,941-404,13))
    p = Pose()
    p.bevel = .54
    p.box(I,(0,-7,0),(23,11,14),INK)
    p.box(I,(0,-4,0),(16,16,16),GOLD)
    s.rig.mesh(s,base,p)
    scope = s.rig.add('Telescope - right ascension',36.2,lambda t:
        rz(.684+.153*sin(t*tau+.42)) @ rx(-1.063+.15*sin(t*tau)),base)
    p = Pose()
    p.bevel = .36
    for z,r,h,c in [(4,13,13,STEEL),(17,11,18,GOLD),(25,12,4,INK),(39,10,26,'f8bd73m'),
                    (50,12,4,INK),(58,11,13,WHITE),(64,12,4,STEEL),(67,10,3,INK),
                    (69,8,1.3,'163670'),(70,6,1,'186080m')]:
        p.drum(at(z=z),r,h,16,c)
    p.box(I,(3,3,71),(3,2,1),'91eaff+1')
    s.rig.mesh(s,scope,p,ao=3)


def flyby(s):
    # The return leg passes below the horizon behind the observatory and outside the camera.
    path = [(837,166,56),(989,101,73),(1180,81,78),(1390,89,71),(1610,112,55),
            (1851,135,45),(2058,458,28),(1781,1193,12),(524,1351,9),
            (326,737,10),(463,502,24),(618,342,38)]
    def track(t):
        x,y,size = spline(path,t)
        return at(x,941-y,-378) @ rz(.58-.19*sin(t*tau)) @ Matrix.Scale(size,4)
    root = s.rig.add('Survey satellite',43.7,track)
    articulate(s,root,'Survey',satellite,19.4,.103,phase=.047)


def rover(s):
    # A resting mapping rover. Its quiet optical scan follows the first pass of the probe.
    base = at(993,941-869,392) @ rx(.265) @ ry(-.88) @ Matrix.Scale(.902,4)
    root = s.rig.add('Luna - bogie',1,lambda t:base)
    s.rig.contact(s,root,75,31)
    alloy,tyre = 'b7caffm','101931'
    p = Pose()
    p.bevel = .46
    p.box(I,(0,21,0),(41,19,66),INK)
    p.box(I,(0,25,-2),(42,14,61),WHITE)
    p.box(I,(0,31,-7),(49,5,55),STEEL)
    p.box(I,(0,23,32),(39,11,7),alloy)
    p.box(I,(0,22,36),(29,7,3),INK)
    p.box(I,(0,28,21),(24,9,13),GOLD)
    p.box(I,(0,34,-8),(46,2,47),'274683')
    for i in range(-2,3):
        p.box(I,(i*9,35,-8),(.74,1,47.5),STEEL)
        p.box(I,(0,35,i*9-8),(46.5,1,.6),STEEL)
    for side in (-1,1):
        p.box(I,(side*17,23,36),(6,4,3),'fff0ce+1')
        p.box(I,(side*15,30,-28),(5,11,6),alloy)
        p.box(I,(side*15,46,-28),(1.4,29,1.4),STEEL)
        p.box(I,(side*15,60,-28),(2.6,4,2.4),'ff8132+1')
        x = side*27
        for z in (-31,0,31):
            pipe(p,(x*.667,23,z*.63),(x,11,z),2.65,GOLD)
            wheel = at(x,11,z) @ ry(side*pi/2)
            p.drum(wheel,10.8,11,16,tyre)
            for i in range(10):
                p.box(wheel@rz(i*tau/10),(0,10.6,0),(3.8,1.24,11.8),'202739')
            for pos,r,depth,col in [(5,7.6,3,alloy),(6,5.9,3,INK),(7,3.8,3,GOLD)]:
                p.drum(wheel @ at(z=pos),r,depth,12,col)
    p.drum(at(0,37,20) @ rx(pi/2),7,9,12,INK)
    p.drum(at(0,49,20) @ rx(pi/2),4,22,10,alloy)
    p.drum(at(0,55,20) @ rx(pi/2),5,7,10,GOLD)
    s.rig.mesh(s,root,p,ao=6)
    def optics(t):
        theta,tilt,roll = spline([(.374,-.202,0),(.612,-.389,.023),(.954,-.521,.063),
            (1.287,-.533,.016),(1.353,-.508,.046),(1.486,-.5,.117),(1.436,-.501,.106),
            (1.21,-.37,.054),(.917,.031,-.072),(.854,.03,-.078),(.816,.047,.03),
            (.544,.118,.066),(.322,.132,.067),(.319,.119,.079),(.336,.069,.023)],t)
        return at(0,64,20) @ ry(theta) @ rx(tilt) @ rz(roll)
    head = s.rig.add('Luna - panoramic camera',43.7, optics,root)
    p = Pose()
    p.bevel = .65
    p.box(I,(0,0,0),(37,18,15),WHITE)
    p.box(I,(0,0,6),(34,15,7),INK)
    p.box(I,(0,10,0),(39,3,19),alloy)
    for side in (-1,1):
        p.drum(at(8.13*side,0,9),6.89,6,12,STEEL)
        p.drum(at(8.13*side,0,11),5.58,5.1,12,'040c1b')
        p.drum(at(8.13*side,0,12),3.12,4,10,'3177ccm')
        p.box(I,(8.13*side-1,1,14),(2.3,2.3,2),'affcff+1')
        p.drum(at(side*17,0,-1)@ry(pi/2),6,6,10,GOLD)
    s.rig.mesh(s,head,p,ao=5)

def construct(s):
    globe(s)
    silhouette(s)
    radio(s)
    refractor(s)
    flyby(s)
    rover(s)
