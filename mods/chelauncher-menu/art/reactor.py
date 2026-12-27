"""Induction chamber. A suspended beam, field coils, a gantry drone and a small automaton."""
from math import sin,cos,tau,pi,sqrt
from mathutils import Matrix,Vector
from props import at,rx,ry,rz,Pose,sentinel,plasma
from rig import articulate,spline
from rivers import lake

I = Matrix.Identity(4)
GUN, SILVER, INK = '324858m','afc3d0m','102235'
SHELL, STRIPE, LAMP = 'ecf0ec','ff801d','13e5ff+1'
AXIS = 1204


def pipe(p,start,end,thickness,color,facets=6):
    a,b = Vector(start),Vector(end)
    d = b-a
    transform = Matrix.Translation((a+b)*.5) @ d.to_track_quat('Z','Y').to_matrix().to_4x4()
    p.drum(transform,thickness,d.length+thickness*.76,facets,color)


def field(s):
    # The upper and lower sockets are fixed. The outside of the beam is a tapered
    # cylinder with a continuous angular UV and a longitudinal travel coordinate.
    s.group('Confinement - plasma')
    s.matrix = at(AXIS,941-515,24)
    def section(i,k):
        u,t = i/36,k/72
        r = 18.7+4.1*(2*t-1)**6
        return (r*sin(tau*u),t*270,r*cos(tau*u)),(u,t)
    for k in range(72):
        for i in range(36):
            points,uvs = zip(section(i,k),section(i+1,k),section(i+1,k+1),section(i,k+1))
            s.quad(points,'01daff',11,uvs)
    s.matrix = I
    root = s.rig.add('Confinement - gimbals',7.46,lambda t:
        at(AXIS,941-379+6.6*cos(t*tau),24) @ ry(-.266+.19*sin(t*tau)) @ Matrix.Scale(138,4))
    articulate(s,root,'Gimbal',plasma,23.09,.076)
    for side in (-1,1):
        # The port is viewed from below, and the receiving coil from above.
        y = 247 if side==1 else 512
        radius = 76 if side==1 else 65
        def rot(t):
            return at(AXIS,941-y,24) @ rx(pi/2-side*.196) @ rz(side*tau*t)
        port = s.rig.add('Confinement - socket '+str(side),23.17+side*.727,rot)
        p = Pose()
        p.bevel = .32
        p.rim(I,radius+4,radius-7,13,48,GUN)
        p.rim(at(z=side*6.8),radius+2,radius-.6,1.66,48,LAMP)
        p.rim(I,radius*.495,radius*.453,13,48,SILVER)
        p.rim(I,radius*.427,radius*.382,13,48,'8dfcff+1')
        for k in range(12):
            shoe = rz(tau*k/12) @ at(y=radius*.853)
            p.box(shoe,(0,0,0),(14,29,17),GUN)
            p.box(shoe,(0,8,0),(12,4,19),SILVER)
            p.box(shoe,(0,-7,0),(9,9,18),'ffc124+1' if k%4==0 else LAMP)
            p.box(shoe,(0,16,0),(6,2,12),LAMP)
        s.rig.mesh(s,port,p,ao=7.6)

        # Current filaments on a rotating cage. Slender branches leave the central shaft
        # and rejoin it at an electrode. Their tips are physically attached to the socket.
        for n in range(3):
            def flicker(t):
                return at(AXIS,941-y,24) @ ry(2*tau*t+tau*n/3) @ Matrix.Diagonal(
                    (.88+.113*cos(5*tau*t+n),-side*(.941+.11*sin(4*tau*t+n)),.92,1))
            arc = s.rig.add('Inductor '+str(side)+'/'+str(n),15.9+side*.81+.436*n,flicker)
            p = Pose()
            arc_path = [(58,0,0),(64,9,3),(58,17,-2),(72,23,0),(71,31,-4),(62,38,-8),
                (67,45,-11),(56,48,-17),(53,57,-12),(42,58,-14),(41,64,-12),
                (31,62,-8),(23,68,-7),(12,71,-4)]
            for j,(a,b) in enumerate(zip(arc_path,arc_path[1:])):
                pipe(p,a,b,1.09 if j<9 else .697,'48fcff+1')
            s.rig.mesh(s,arc,p)

    for i,(y,r,tint) in enumerate([(250,218,'03636d'),(302,177,'003d44'),(379,223,'013c48'),(450,183,'023945'),(512,198,'076e71')]):
        def breathe(t):
            size = r*(1+.105*cos(tau*t-i*.823)+.031*sin(3*tau*t))
            return at(AXIS,941-y,186) @ Matrix.Scale(size,4)
        control = s.rig.add('Core - illumination '+str(i),4.97,breathe)
        s.rig.light(s,control,1,tint)
    for i in range(18):
        def ascend(t):
            r = (t+i/18)%1
            q = r/.953
            size = max(.001,min(1,q*9,(1-q)*12))*(.8+.269*cos(5.176*i))
            orbit = 34.1+9*sin(i*1.691)+15*sin(pi*q)**2
            return at(AXIS,941-504+242*q,24) @ ry(q*4.3+i*1.79) @ at(orbit) @ Matrix.Scale(size,4)
        shard = s.rig.add('Core - fleck '+str(i),3.49+.716*sin(i*3.86),ascend)
        p = Pose()
        p.box(I,(0,0,0),(2.21,4.59,2.369),'bcffff+1')
        s.rig.mesh(s,shard,p)
        s.rig.light(s,shard,15,'39bdfa',3.31)


def service(s):
    def patrol(t):
        x,y,z,size,yaw,roll = spline([(954,499,307,98,-.21,.03),(944,483,321,103,-.168,-.078),
            (912,417,376,118,-.254,-.033),(893,418,416,123,-.13,.006),(895,423,431,119,.361,.081),
            (911,457,357,109,.471,.075),(931,496,321,94,.366,.054),(964,547,312,91,.208,.039),
            (998,558,304,87,.195,-.01),(1008,543,292,87,.059,.011),(992,513,306,95,-.125,-.027)],t)
        return at(x,941-y+3.4*sin(5*tau*t),z) @ ry(yaw) @ rz(roll) @ Matrix.Scale(size,4)
    root = s.rig.add('Surveyor - patrol',28.82,patrol)
    articulate(s,root,'Surveyor',sentinel,6.17,.155)
    def lens(t):
        a = tau*t
        return ry(-.32+.34*sin(a)) @ rx(-.19+.106*cos(a)) @ rz(.08*cos(a))
    eye = s.rig.add('Surveyor - lens',6.17,lambda t:lens(t)@at(0,.01,.49),root)
    s.rig.light(s,eye,.44,'25cfff',.067)
    for side in (-1,1):
        jet = s.rig.add('Surveyor - jet '+str(side),6.17,lambda t:
            lens(t) @ at(side*.66,-.301-.024*sin(t*tau*6)),root)
        s.rig.light(s,jet,.497,'0b8dff',.089)


def automaton(s):
    # A small watchcat sits at the right edge of the service walkway.
    base = at(1273,941-832,897) @ rx(.192) @ ry(-.704) @ Matrix.Scale(77,4)
    root = s.rig.add('Watchcat - chassis',1,lambda t:base)
    s.rig.contact(s,root,.81,.314)
    p = Pose()
    p.bevel = .012
    p.box(I,(0,.352,0),(.532,.493,.493),GUN)
    p.box(I,(0,.39,.072),(.441,.322,.428),SHELL)
    p.box(I,(0,.4,.299),(.25,.2,.043),INK)
    for j in range(3):
        p.box(I,(0,.357+j*.052,.324),(.136,.019,.011),LAMP if j<2 else SILVER)
    for side in (-1,1):
        p.box(at(.264*side,.226,-.17) @ rx(.467),(0,0,0),(.186,.373,.319),SILVER)
        p.drum(at(.362*side,.271,-.14) @ ry(pi*.5),.124,.049,12,INK)
        p.drum(at(.389*side,.271,-.14) @ ry(pi*.5),.087,.031,12,STRIPE)
        p.drum(at(.398*side,.271,-.14) @ ry(pi*.5),.055,.046,8,GUN)
        p.box(I,(side*.219,.066,-.017),(.208,.126,.284),GUN)
        p.box(I,(side*.157,.217,.205),(.124,.261,.162),GUN)
        p.box(I,(side*.157,.161,.205),(.136,.081,.173),STRIPE)
        p.box(I,(side*.157,.077,.246),(.159,.113,.276),SHELL)
        p.box(I,(side*.157,.018,.246),(.163,.035,.28),INK)
    p.drum(at(y=.604)@rx(pi/2),.199,.186,12,INK)
    p.drum(at(y=.634)@rx(pi/2),.221,.067,12,STRIPE)
    s.rig.mesh(s,root,p,ao=.192)
    def watch(t):
        # Repeat at half the drone's flight period, pausing to glance at the viewer.
        yaw,tilt,roll = spline([(-.112,-.356,.03),(-.081,-.334,-.077),(-.091,-.337,-.083),
            (.535,-.063,.127),(.634,-.083,.112),(.604,-.106,.094),(.628,-.143,.085),
            (.281,-.314,-.03),(.106,-.446,.028),(-.129,-.45,.027),(-.155,-.392,.03)],t)
        return base @ at(0,.847,.026) @ ry(yaw) @ rx(tilt) @ rz(roll)
    head = s.rig.add('Watchcat - follows the drone',14.41,watch)
    p = Pose()
    p.bevel = .014
    p.box(I,(0,0,0),(.646,.469,.476),SHELL)
    p.box(I,(0,-.013,.191),(.559,.385,.151),GUN)
    p.box(I,(0,-.017,.252),(.516,.309,.077),'09111a')
    p.box(I,(0,-.067,.298),(.047,.031,.013),'ff903e+1')
    for side in (-1,1):
        p.drum(at(side*.329,0,-.045) @ ry(pi*.5),.141,.089,12,INK)
        p.drum(at(side*.37,0,-.045) @ ry(pi*.5),.106,.059,10,STRIPE)
        p.drum(at(side*.396,0,-.045) @ ry(pi*.5),.071,.068,10,SILVER)
        ear = at(side*.207,.19,-.038) @ rz(-.071*side)
        p.box(ear,(0,.093,0),(.178,.247,.188),GUN)
        p.box(ear,(side*.036,.227,0),(.105,.136,.181),SHELL)
        p.box(ear,(side*.026,.126,.094),(.099,.115,.033),STRIPE)
        p.box(ear,(side*.036,.189,.108),(.053,.081,.028),STRIPE)
    s.rig.mesh(s,head,p,ao=.154)
    def blink(t):
        return at(0,.008,.303) @ Matrix.Diagonal((1,max(.067,min(1,abs(t-.272)*39)),1,1))
    eyes = s.rig.add('Watchcat - displays',5.49,blink,head)
    p = Pose()
    for side in (-1,1):
        p.box(I,(side*.123,0,0),(.049,.139,.016),'4af6ff+1')
        p.box(I,(side*.123,0,0),(.079,.097,.016),'42eefa+1')
    s.rig.mesh(s,eyes,p)
    s.rig.light(s,eyes,.321,'095267',.021)
    for i in range(7):
        def wag(t):
            m = base @ at(0,.158,-.231)
            for k in range(i+1):
                m = m @ ry((-.43,-.29,-.21,-.064,-.09,.098,.043)[k]+.075*sin(tau*t-.37*k))
                m = m @ rx((-.099,.085,.081,.336,.411,.489,.38)[k]+.106*sin(tau*t-.49*k))
                if k<i: m = m @ at(z=-.136)
            return m
        link = s.rig.add('Watchcat - tail '+str(i),6.75,wag)
        p = Pose()
        p.bevel = .005
        p.box(I,(0,0,-.053),(.088,.088,.111),INK)
        p.box(I,(0,0,-.127),(.107,.106,.074),[SILVER,GUN,STRIPE,GUN,SILVER,STRIPE,LAMP][i])
        s.rig.mesh(s,link,p)
        if i==6:
            s.rig.light(s,link,.279,'187b9c',.098)


def construct(s):
    field(s)
    service(s)
    automaton(s)
    # A glancing view of the wet metal grating. The cutout follows its perspective.
    shore = [(916,934),(1031,843),(1130,730),(1155,710),(1253,710),
             (1307,779),(1399,872),(1461,935)]
    lake(s,shore,[(916,941),(1461,941)],[],[(916,613),(1461,613)],'084456',depth=122,pitch=1.36,step=5)
