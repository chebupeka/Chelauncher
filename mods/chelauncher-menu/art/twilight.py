"""Moonlit inlet. A fox listens to the moths while water lilies rock in the shallows."""
from math import sin,cos,tau,pi,atan
from mathutils import Matrix
from props import at,rx,ry,rz,Pose
from rig import spline
from rivers import lake,curve
from wildlife import moth,chimney

I = Matrix.Identity(4)
GINGER, HONEY, RUST, CREAM, SOCK = 'ed6b25','ff9c3d','ae3f15','fff1cd','392434'


def fox(s):
    # Small alert vixen on the turf step. Two sets of paws support the haunches.
    base = at(1347,941-542,488) @ rx(.125) @ ry(-.824) @ Matrix.Scale(78,4)
    floor = s.rig.add('Vixen - paws',1,lambda t:base)
    p = Pose()
    p.bevel = .005
    for side in (-1,1):
        p.box(at(.189*side,.201,-.175) @ rx(.4),(0,0,0),(.205,.344,.364),RUST)
        p.box(I,(side*.194,.065,-.047),(.169,.117,.263),SOCK)
        p.box(I,(side*.105,.25,.159),(.115,.326,.144),GINGER)
        p.box(I,(side*.105,.13,.178),(.117,.18,.125),SOCK)
        p.box(I,(side*.105,.051,.23),(.123,.099,.206),'2f222c')
        for d in (-1,0,1):
            p.box(I,(side*.105+.036*d,.039,.334),(.022,.019,.016),'865448')
    s.rig.mesh(s,floor,p,shadow=3,ao=.094)

    chest = s.rig.add('Vixen - breathing',4.72,lambda t:
        base @ at(0,.388+.012*sin(tau*t),-.039) @ rx(.305+.028*cos(tau*t)))
    p = Pose()
    p.bevel = .009
    p.box(I,(0,0,-.029),(.435,.496,.483),GINGER)
    p.box(I,(0,.082,-.113),(.368,.42,.406),'d45216')
    p.box(I,(0,.181,.024),(.392,.316,.399),HONEY)
    p.box(I,(0,.096,.2),(.279,.284,.162),CREAM)
    p.box(I,(0,-.059,.208),(.163,.116,.103),'e6b987')
    p.box(I,(0,.214,.167),(.354,.133,.178),'ffecc2')
    s.rig.mesh(s,chest,p,shadow=3,ao=.18)

    def listening(t):
        # The eyes stop on the lake, then look back toward the lantern at the door.
        yaw,roll,nod = spline([(-.15,.016,.093),(-.115,.019,.112),(-.114,.011,.094),
            (-.344,-.065,.124),(-.352,-.048,.108),(.263,.007,-.077),(.644,-.113,-.1),
            (.65,-.119,-.104),(.653,-.042,-.067),(.568,.01,-.01),(.208,.027,.02),
            (.093,.038,.045),(.015,.051,.066),(-.18,.017,.041)],t)
        return base @ at(0,.751+.011*sin(4*tau*t),.099) @ ry(yaw) @ rz(roll) @ rx(nod)
    head = s.rig.add('Vixen - listens',18.88,listening)
    p = Pose()
    p.bevel = .005
    p.box(I,(0,.036,0),(.55,.41,.429),GINGER)
    p.box(I,(0,.125,.02),(.45,.295,.332),'fc822c')
    p.box(I,(0,-.058,.061),(.579,.167,.395),CREAM)
    p.box(I,(0,-.148,.13),(.377,.066,.235),'e8b588')
    p.box(I,(0,.016,.184),(.355,.109,.133),HONEY)
    p.box(I,(0,-.071,.31),(.237,.124,.227),CREAM)
    p.box(I,(0,.001,.301),(.17,.064,.209),HONEY)
    p.box(I,(0,-.003,.439),(.112,.084,.085),'201924')
    p.box(I,(0,.035,.447),(.076,.016,.044),'523948')
    p.box(I,(0,-.078,.422),(.013,.072,.022),'a35c35')
    for side in (-1,1):
        p.box(I,(side*.25,-.011,.092),(.144,.14,.272),'e8621d')
        p.box(I,(side*.284,-.048,.035),(.138,.123,.241),CREAM)
        p.box(I,(side*.248,-.115,.062),(.147,.073,.267),CREAM)
        p.box(I,(side*.139,.145,.219),(.074,.029,.019),'ffc55a')
    s.rig.mesh(s,head,p,shadow=3,ao=.13)
    for side in (-1,1):
        def flick(t):
            progress = (t+.138*side)%1
            arc = max(0,1-abs(progress-.35)*15)
            return at(.183*side,.205,-.015) @ rz(-side*(.138+.023*cos(tau*t)+.47*arc**2)) @ ry(side*.224)
        ear = s.rig.add('Vixen - ear '+str(side),5.31+side*.651,flick,head)
        p = Pose()
        p.bevel = .005
        p.box(I,(0,.111,0),(.177,.272,.138),'cd4b16')
        p.box(I,(0,.156,0),(.131,.255,.141),SOCK)
        p.box(I,(0,.263,0),(.065,.094,.112),'241c2a')
        p.box(I,(0,.095,.075),(.112,.181,.031),'ffb788')
        p.box(I,(0,.183,.076),(.067,.098,.029),'ffeaca')
        s.rig.mesh(s,ear,p,shadow=3,ao=.05)

    def blink(t):
        height = min(1,max(.046,min(abs(t-.23)*53,abs(t-.81)*48)))
        return at(0,.061,.248) @ Matrix.Diagonal((1,height,1,1))
    eyes = s.rig.add('Vixen - blink',7.72,blink,head)
    p = Pose()
    for side in (-1,1):
        p.box(I,(side*.154,0,0),(.067,.081,.043),'150f1a')
        p.box(I,(side*.155-.011,.021,.023),(.022,.025,.009),'fff6d0+1')
    s.rig.mesh(s,eyes,p)

    # A continuous sweep in five joints. Accumulating the joint angles keeps the tip attached.
    def pose(t,index):
        m = base @ at(.036,.131,-.262)
        for j in range(index+1):
            bend = .27*sin(tau*t-.49*j)
            m = m @ ry((-.493,-.268,-.24,-.251,-.273)[j]+bend*.24)
            m = m @ rx((.082,-.073,-.03,.202,.18)[j]+bend*(.18+.107*j))
            if j<index: m = m @ at(z=-.169)
        return m
    for index in range(5):
        joint = s.rig.add('Vixen - tail '+str(index),6.36,lambda t:pose(t,index))
        radius = [.21,.252,.308,.275,.212][index]
        p = Pose()
        p.bevel = .009
        p.box(I,(0,0,-.09),(radius,radius*.921,.242),[RUST,GINGER,GINGER,CREAM,CREAM][index])
        p.box(I,(0,.451*radius,-.078),(.75*radius,.184*radius,.183),[GINGER,HONEY,HONEY,CREAM,'fff7db'][index])
        if index==4: p.box(I,(0,.011,-.213),(.116,.131,.091),CREAM)
        s.rig.mesh(s,joint,p,shadow=3,ao=.048)


def lily(s,number,x,y,size,depth,phase,flower):
    # The lilypad sits a finger above the mean waterline. The pitch puts its front
    # edge on the same plane as the open water instead of clipping it like a decal.
    def float_pad(t):
        a = (t+phase)*tau
        return (at(x+1.63*cos(a),941-y+3.99+1.46*sin(a),depth+2*sin(a+.7))
                @ rx(atan(1/3.5)+.043*sin(a+.31)) @ rz(.047*cos(a))
                @ ry(.26*cos(phase*tau)+.034*sin(a)) @ Matrix.Scale(size,4))
    root = s.rig.add('Lily '+str(number),4.94+.49*sin(number*1.418),float_pad)
    p = Pose()
    s.rig.floats[root] = 3.99
    p.bevel = .012
    p.drum(at(0,.026,0) @ rx(pi/2),.432,.11,8,'446b2a')
    for i,(dx,dz,r) in enumerate([(-.687,.19,.56),(.614,.21,.595),(-.28,-.456,.559),(.49,-.45,.485)]):
        pad = at(dx,.025*i,dz) @ ry(i*1.78+phase) @ rx(pi/2)
        p.drum(pad,r,.098,8,'195246')
        p.drum(pad @ at(z=-.057),r*.965,.064,8,['599547','638a41','81a551','497737'][i])
        p.box(pad,(0,.015,-.094),(.019,r*1.46,.021),'a0bf58')
    s.rig.mesh(s,root,p,ao=.103)
    if not flower:
        return
    bloom = s.rig.add('Lily '+str(number)+' - heart',9.72,
        lambda t:at(0,.413+.024*sin(t*tau),0) @ ry(.087*sin(tau*t)),root)
    p = Pose()
    p.drum(at(0,-.213,0) @ rx(pi/2),.182,.189,8,'738439')
    for ring in range(2):
        for i in range(7):
            rot = ry(tau*(i+.54*ring)/7)
            petal = rot @ at(0,-.219,.052) @ rx(1.047-.531*ring) @ Matrix.Scale(.823,4)
            blade = [(-.14,.28),(-.077,.072),(0,-.013),(.08,.071),(.144,.277),(.085,.462),(0,.566),(-.087,.461)]
            p.prism(petal,blade,.088,['ff90bf','ffd1e1'][ring])
            p.prism(petal @ at(z=.049),[(.56*a,.82*b) for a,b in blade],.025,['f75589','ff9cbe'][ring])
    p.box(I,(0,-.05,0),(.253,.296,.253),'ffac3a+1')
    p.box(I,(0,.115,0),(.167,.144,.167),'fff4b1+1')
    s.rig.mesh(s,bloom,p)
    s.rig.light(s,bloom,1.18,'ab5017',.511)


def water(s):
    shore = [(251,532),(587,532),(661,540),(743,551),(802,558),(868,565),(885,569),
             (886,587),(935,588),(1018,595),(1108,592),(1167,592),(1243,598),(1320,602),
             (1448,613),(1574,618),(1674,622)]
    bank = [(251,533),(265,516),(308,524),(330,586),(344,584),(362,568),(380,572),(391,634),
            (425,642),(439,673),(452,681),(473,654),(503,680),(526,730),(553,684),(590,678),
            (605,730),(649,764),(684,791),(741,804),(754,851),(769,806),(785,780),(806,788),
            (811,838),(841,835),(870,820),(903,853),(913,874),(947,870),(1000,885),(1073,899),
            (1110,928),(1162,894),(1187,876),(1224,907),(1243,920),(1286,889),(1335,887),
            (1347,866),(1377,846),(1395,826),(1422,840),(1437,803),(1457,790),(1472,758),
            (1510,764),(1537,655),(1569,650),(1599,655),(1620,688),(1651,685),(1674,642)]
    axis = [(251,535),(559,535),(820,566),(887,582),(1035,590),(1246,597),(1674,619)]
    lake(s,shore,bank,[],axis,'072653',depth=122,pitch=3.5,step=5)
    beds = [(505,637,44,True),(565,670,34,False),(668,678,49,True),(733,731,25,False),
            (662,768,56,True),(789,781,37,False),(1145,804,38,False),(1221,826,44,False),
            (1298,783,69,True),(1405,720,54,True),(1434,654,37,False),(1517,648,23,False)]
    for i,(x,y,r,flower) in enumerate(beds):
        lily(s,i,x,y,r,122+3.5*(y-curve(axis,x)),i*.817%1,flower)


def fireflies(s):
    # Tiny lantern beetles follow independent closed arcs, resting in the lee of each plant.
    paths = [
        [(894,486),(886,472),(871,477),(836,509),(779,523),(759,519),(783,503),(826,521),(885,507)],
        [(1424,771),(1442,753),(1431,693),(1386,653),(1344,674),(1329,704),(1354,699),(1412,737)],
        [(893,647),(823,623),(770,617),(795,596),(862,601),(929,589),(995,606),(963,621)],
        [(343,722),(394,684),(395,657),(332,634),(275,571),(238,579),(237,633),(306,677)],
        [(834,774),(743,751),(726,716),(734,688),(783,696),(852,691),(887,714),(865,773)],
        [(1509,407),(1487,430),(1493,459),(1547,472),(1590,443),(1594,413),(1540,376)],
        [(1101,733),(1071,800),(1053,814),(1098,825),(1154,795),(1141,753),(1109,721)],
        [(334,527),(344,509),(350,472),(338,433),(289,418),(216,456),(245,511)]]
    for i,path in enumerate(paths):
        def dance(t):
            x,y = spline(path,t+.219*i)
            size = max(.001,.49+.47*sin(2*tau*t+.47*i)+.179*cos(3*tau*t+.81*i))
            return at(x,941-y+2*sin(tau*5*t),1339) @ ry(tau*t*3) @ Matrix.Scale(size,4)
        control = s.rig.add('Firefly '+str(i),11.38+.693*i,dance)
        p = Pose()
        p.box(I,(0,0,0),(3.8,4.2,3.8),'fff17c+1')
        p.box(I,(0,0,0),(2.6,2.4,4.64),'ffffe7+1')
        s.rig.mesh(s,control,p)
        s.rig.light(s,control,37,'fb9406',3)


def construct(s):
    fox(s)
    chimney(s,'Peat fire',1375,207,36,9.43,107,'98bfee')
    water(s)
    fireflies(s)
    moth(s,'Glasswing',[(1463,677,1259,31,.245,.37),(1494,671,1312,28,.238,.48),
            (1554,635,1232,25,.25,-.11),(1578,621,1294,31,.378,-.069),
            (1513,607,1223,22,-.166,-.25),(1432,612,1128,23,-.464,.288),
            (1377,652,1157,22,-.45,.29),(1383,686,1155,25,-.04,.412),
            (1410,700,1104,23,.141,.46)],21,.704,.025,'37cbfc','cffff5')
    moth(s,'Lamp moth',[(227,558,1348,27,.089,.082),(214,542,1317,29,.137,.24),
            (162,516,1345,23,.119,.641),(112,503,1364,26,-.016,.36),
            (103,476,1243,25,.11,-.26),(196,452,1211,17,.026,-.42),
            (289,507,1238,19,.351,-.21),(341,531,1176,22,.114,.185),
            (354,563,1171,27,.28,.112),(307,574,1201,28,-.099,-.145)],
            23.8,.61,.785,'f9c158','fffbd4')
