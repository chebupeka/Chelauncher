"""Watermill, escapement and tower clock. The wheel receives water over its left shoulder."""
from math import sin,cos,pi,tau
from mathutils import Matrix
from props import at,rx,ry,rz,Pose,wheel
from rig import spline
from rivers import lake
from wildlife import gull,chimney

I = Matrix.Identity(4)
IRON = '3b2b2am'
OAK = '91491d'
BRASS = 'f7a640m'
GILT = 'ffcb69m'
WOOD = '622c16'


def millwheel(s):
    # The outer paddles intersect the jet at the -X side and dip 8 units into the water.
    axle = at(949,941-588,57) @ ry(.463) @ rx(-.064) @ Matrix.Scale(181,4)
    local = (ry(.54) @ rx(-.055)).inverted()
    bone = s.rig.add('Overshot wheel',23.8,lambda t: axle @ rz(tau*t) @ local)
    p = Pose()
    wheel(p,0)
    p.bevel = .0052
    s.rig.mesh(s,bone,p,shadow=15,ao=.22)
    p = Pose()
    p.drum(axle @ at(z=.173),.066,.843,16,WOOD)
    p.drum(axle @ at(z=.596),.131,.12,16,IRON)
    p.drum(axle @ at(z=.661),.095,.024,12,BRASS)
    p.drum(axle @ at(z=.695),.063,.061,6,WOOD)
    p.drum(axle @ at(z=.73),.023,.022,6,GILT)
    base = axle @ at(0,0,.545)
    for side in (-1,1):
        arm = base @ rz(side*.302)
        p.box(arm,(0,-.476,0),(.103,1.103,.14),WOOD)
        p.box(arm,(0,-.534,.071),(.066,.86,.021),OAK)
        for h in (.18,.614,.838):
            p.box(arm,(0,-h,0),(.108,.065,.158),IRON)
            p.box(arm,(0,-h+.024,0),(.111,.008,.163),BRASS)
            p.drum(arm @ at(0,-h,.086),.012,.013,6,GILT)
    p.box(base,(0,-.545,0),(.45,.065,.17),OAK)
    p.box(base,(0,-.533,.09),(.443,.014,.017),BRASS)
    p.box(base,(0,-.067,0),(.311,.136,.183),WOOD)
    p.bevel = .76
    s.rig.mesh(s,s.rig.add('Wheel support',1,lambda t:I),p,shadow=21,ao=23)


def flume(s):
    # Carved channel, copper straps and a closed header box over the masonry.
    root = at(850,941-443,57) @ ry(-.37) @ rx(.029)
    p = Pose()
    p.box(root,(0,3,-76),(84,49,16),'472819')
    p.box(root,(0,5,-65),(65,33,12),'1e1520')
    p.box(root,(0,-9,-35),(71,9,83),WOOD)
    p.box(root,(0,-13,-35),(75,5,85),IRON)
    for sign in (-1,1):
        side = root @ at(30*sign)
        p.box(side,(0,4,-35),(9,24,82),OAK)
        p.box(side,(0,16,-35),(10,4,82),BRASS)
        p.box(side @ rx(-.721),(0,-36,-29),(7,7,93),WOOD)
        for dz in (3,-33,-68):
            p.box(side,(0,4,dz),(12,30,6),IRON)
            p.drum(side @ at(0,8,dz+3),2.73,2,8,BRASS)
            p.box(side,(0,19,dz),(13,3,7),GILT)
    p.bevel = 1.12
    s.rig.mesh(s,s.rig.add('Aqueduct',1,lambda t:I),p,shadow=7,ao=14)
    s.matrix = root
    s.waterfall(0,0,0,48,308,143,12,run=65)
    s.matrix = at(1353,941-675,128) @ ry(-.55) @ rx(.06)
    s.waterfall(0,0,0,15,140,17,12,run=1)


def gear(s, name, center, radius, teeth, start, duration):
    x,y = center
    root = at(x,941-y,95) @ ry(-.26) @ rx(-.023) @ Matrix.Scale(radius,4)
    bone = s.rig.add(name,abs(duration), lambda t: root @ rz(start+tau*t*(1 if duration>0 else -1)))
    p = Pose()
    p.rim(I,.947,.739,.17,36,'c2792bm')
    p.rim(at(z=.096),.911,.864,.053,36,GILT)
    p.rim(at(z=.084),.737,.69,.067,36,'f1a94am')
    p.drum(I,.324,.204,16,'aa5b21m')
    p.drum(at(z=.14),.243,.151,16,GILT)
    p.drum(at(z=.223),.164,.115,8,IRON)
    p.drum(at(z=.282),.078,.023,6,'e69833m')
    for i in range(teeth):
        arm = rz(i*tau/teeth)
        p.box(arm,(0,.981,0),(2.81/teeth,.222,.176),BRASS)
        p.box(arm,(0,1.067,.006),(2.62/teeth,.028,.181),GILT)
        if i%(teeth//6)==0:
            p.box(arm,(0,.501,0),(.141,.481,.154),'dc842dm')
            p.drum(arm @ at(0,.801,.106),.042,.059,8,IRON)
    p.bevel = .016
    s.rig.mesh(s,bone,p,shadow=7,ao=.42)


def tower(s):
    # Drive ratios preserve pitch velocity. A full hand rotation takes 60/3600/43200 seconds.
    gear(s,'Main gear',(1249,314),47,18,.11,24)
    gear(s,'Pinion',(1320,345),31.34,12,.069,-16)
    face = at(1097.3,941-204.8,56) @ ry(-.486) @ rz(.061)
    p = Pose()
    p.drum(face,48,5,42,'7c3513m')
    p.drum(face @ at(z=3),46.7,3,42,'d57519+0.7')
    p.drum(face @ at(z=5),43.4,1,42,'f69732+0.9')
    p.drum(face @ at(z=5.6),37.4,.4,42,'ffad49+1')
    p.rim(face @ at(z=6),49.8,46.6,4.7,48,'b96a2am')
    p.rim(face @ at(z=8.5),48.6,47.36,1.18,48,GILT)
    for i in range(60):
        f = face @ rz(i*tau/60)
        p.box(f,(0,41,6.6),(2.76 if not i%5 else .91,7 if not i%5 else 2.4,1.39),'562510')
    s.rig.mesh(s,s.rig.add('Clock face',1,lambda t:I),p)
    for n,(name,period,phase,length,width,color) in enumerate([
            ('Hours',43200,10.15/12,27,4.1,'2c1e19'),('Minutes',3600,.15,36,3.14,'312124'),
            ('Seconds',60,.536,39,1.37,'aa2b10')]):
        bone = s.rig.add(name,period,lambda t:face @ at(z=8+2*n) @ rz(-tau*(t+phase)))
        p = Pose()
        p.box(I,(0,length*.375,0),(width,length*1.235,1.48),color)
        p.drum(at(z=1),4.39-n*.51,2,12,'462016')
        p.drum(at(z=2.2),1.81,1,12,GILT)
        s.rig.mesh(s,bone,p)


def river(s):
    shore = [(213,662),(308,669),(397,667),(479,662),(520,660),(527,697),(591,693),
             (615,695),(616,720),(659,717),(665,726),(682,725),(695,733),(773,733),
             (886,741),(969,750),(1029,752),(1038,764),(1077,763),(1085,778),(1134,782),
             (1164,775),(1294,774),(1307,799),(1435,804),(1450,809),(1518,813),(1524,826),
             (1573,829),(1604,838),(1675,848)]
    bank = [(213,680),(273,688),(294,695),(338,705),(378,712),(433,731),(470,719),
            (531,739),(610,735),(632,735),(710,757),(787,781),(798,789),(849,800),
            (961,832),(1052,857),(1150,893),(1234,925),(1304,945),(1675,946)]
    rocks = [
        [(290,718),(290,689),(335,687),(342,710)],
        [(385,728),(388,695),(448,692),(450,729)],
        [(452,703),(474,680),(495,678),(525,637),(570,624),(620,636),(637,727)],
        [(515,757),(521,722),(585,714),(614,721),(610,769)],
        [(782,838),(796,792),(844,779),(903,783),(927,790),(930,837)],
        [(935,872),(948,842),(979,828),(1036,815),(1082,821),(1113,852),(1135,896),(1125,908)],
        [(1140,794),(1151,774),(1194,773),(1221,792),(1215,811),(1134,801)],
        [(1140,897),(1148,872),(1189,865),(1225,879),(1235,902),(1155,905)],
        [(1364,944),(1384,913),(1438,889),(1497,897),(1526,926),(1574,945)]]
    axis = [(213,652),(479,684),(705,731),(970,746),(1230,784),(1530,824),(1673,840)]
    lake(s,shore,bank,rocks,axis,'17313b',step=4)
    from wildlife import duck
    from math import atan2
    from rivers import curve
    def swim(t):
        a = tau*t+.23
        x = 1321+127*sin(a)
        y = 842-12*cos(a)+(x-1321)*.085
        return x,941-y,260+2.1*(y-curve(axis,x)), -atan2(.42*sin(a),cos(a))
    duck(s,'Mallard',swim,38,43)
    def follow(t):
        x,y,z,yaw = swim(t)
        return x,y-20,z+42,yaw
    duck(s,'Duckling',follow,38,26,-.063,True)


def construct(s):
    millwheel(s)
    flume(s)
    tower(s)
    river(s)
    chimney(s,'High stack',1322,111,28,6.39,86,'e7b28d')
    chimney(s,'Foundry',1433,132,22,6.92,73,'d1b3a5')
    chimney(s,'Workshop',1465,144,20,6.22,54,'dcaf92')
    # The birds turn high above the ridge, then leave the frame to the west.
    path = [(644,685,-290,25,-.08),(749,708,-340,22,-.16),(853,753,-330,21,.04),
            (936,805,-309,19,.35),(966,881,-290,17,.42),(917,945,-275,16,.22),
            (751,986,-240,17,-.49),(533,961,-245,20,-.55),(428,887,-222,22,-.11),
            (384,762,-220,23,.07),(425,694,-259,26,.17),(524,665,-278,26,.38)]
    for i,offset in enumerate([(0,0,0),(0,14,-3),(-7,1,-2)]):
        gull(s,'Swift '+str(i),path,27,-.036*i,offset,1-.118*i,3.54+.53*i,True)
