"""The amber vault. Twin braziers, a counter-rotating lock and bats in the skylight."""
from math import sin,cos,tau,pi,sqrt
from mathutils import Matrix
from props import at,rx,ry,rz,Pose,flyer
from rig import articulate,spline
from wildlife import flight
from rivers import lake

I = Matrix.Identity(4)
FLAME = 18


def brazier(s,name,x,y,radius,bias):
    # Fire warms the wall first. Nested light sources are offset in time to keep the energy
    # stable while individual flames turn over in the bed of coals.
    for i,(r,tint,level) in enumerate([(5.36,'632009',.57),(2.93,'6e2b09',1.02),(1.72,'7e3209',1.45)]):
        def pulse(t):
            a = (t+bias)*tau
            motion = .14*sin(a)+.045*sin(a*3.0)+.051*cos(a*5)
            return at(x+sin(a)*6,941-y+radius*(level+motion),271+i*11) @ Matrix.Scale(radius*r*(1+motion*.578),4)
        control = s.rig.add(name+' - bounce '+str(i),2.96-.511*i+bias*.4,pulse)
        s.rig.light(s,control,1,tint)

    # Each fillet is a three-dimensional stepped volume with a bright heart, a tapered
    # waist and its own lifetime. Stagger the heat pulses so no neighbouring tips repeat.
    for n in range(53):
        phase = (.381966*n+bias)%1
        zone = n%5
        row = (.75487766624*n)%1*2-1
        birth = row*radius*(.54 if zone==0 else .927)
        height = radius*(1.307+1.234*(1-abs(row))+.44*sin(n*6.163))
        amplitude = .3 if zone==0 else .47
        def rise(t):
            a = (t+phase)%1
            q = a/.938
            fade = max(.001,min(1,q*17,(1-q)*12))
            offset = birth*(1-.545*q)+radius*(.237*q*sin(6.7*q+n*.429)+.14*sin(9*q+1.34*n))
            altitude = max(0,q)*height*(.73+.27*q)
            scale = (.411+.086*sin(n*6.54))*(1-.728*q)*fade
            return (at(x+offset,941-y+altitude,93+17*zone+16*cos(n*4.33))
                    @ rz(amplitude*.149*sin(n+q*7.52)) @ ry(.617*n+.25*q)
                    @ Matrix.Scale(max(.0002,scale*radius),4))
        control = s.rig.add(name+' - flame '+str(n),1.285+.243*sin(n*12.921)+.085*bias,rise)
        s.rig.phases[control] = phase
        p = Pose()
        p.box(I,(0,0,0),(1.0,1.79,.941),'ff8631+1')
        p.box(I,(.316,.64,.14),(.641,1.51,.748),'ff903e+1')
        p.box(I,(-.138,-.679,.246),(.799,.85,.656),'ffe061+2')
        s.rig.mesh(s,control,p,FLAME)

    for i in range(12):
        def ember(t):
            q = ((t+i/12)%1)/.92
            size = max(.001,min(1,q*13,(1-q)*6))*(.811+.318*sin(i*1.578))
            drift = (.643*sin(6.394*i)+.496*sin(5*q+3*i))*(.51+q)
            return (at(x+radius*drift,941-y+47+q*(116+36*cos(i*7.466)),213+11*sin(i))
                    @ ry(5*q) @ rz(.37*sin(i+q*8)) @ Matrix.Scale(size,4))
        spark = s.rig.add(name+' - ember '+str(i),2.574+.862*cos(i*7.353)+bias,ember)
        p = Pose()
        p.box(I,(0,0,0),(2.69,3.8,2.52),'ff971d+1')
        s.rig.mesh(s,spark,p)
        s.rig.light(s,spark,19.5,'ff6c14',2.4)


def seal(s):
    # The latch in the centre of the doors has two geared, independently turning wards.
    root = at(1220,941-432,54) @ ry(-.042) @ rx(.029)
    pivot = s.rig.add('Seal - latch',1,lambda t:root)
    p = Pose()
    p.bevel = .584
    p.drum(I,61,13,16,'482317m')
    p.drum(at(z=7),54,12,16,'261e24')
    p.drum(at(z=13),48,6,16,'96471am')
    p.drum(at(z=16),41.35,6.41,16,'391a13')
    p.rim(at(z=21),39,33,5,4,'ff9c26m')
    for i in range(4):
        beam = rz(tau*i/4)
        p.box(beam,(0,65,-5),(17.4,28,6),'4c2c19')
        p.box(beam,(0,67,0),(12,23,4),'ae6222m')
        p.box(beam,(0,65,3),(5,11,2),'ff8d19+1')
    s.rig.mesh(s,pivot,p,shadow=7,ao=8)
    for i in range(2):
        def rotate(t):
            return at(z=16+i*7) @ rz(tau*t*(1 if i==0 else -1))
        control = s.rig.add('Lock - ward '+str(i),41 if i else 61,rotate,pivot)
        r,n = (55.7,24) if i==0 else (41.86,14)
        p = Pose()
        p.bevel = .242
        p.rim(I,r+1.6,r-.718,4,36,'cd7e30m')
        for k in range(n):
            pos = rz(k*tau/n) @ at(y=r)
            p.box(pos,(0,0,0),(6,9,5.75),'67371dm')
            p.box(pos,(0,0,3.55),(3.75,4.55,2),'ffba39+1' if k%3==0 else 'df7d21m')
        s.rig.mesh(s,control,p,ao=3)
    def turn(t):
        return at(z=40) @ ry(tau*t+.196*sin(tau*t)) @ rx(.013*sin(tau*t))
    gem = s.rig.add('Lock - amber',16.28,turn,pivot)
    p = Pose()
    for i in range(8):
        def point(j,h,r):
            return (r*cos(j*pi/4),h,r*sin(j*pi/4))
        top,bottom = (0,38,0),(0,-38,0)
        a,b = point(i,0,29),point(i+1,0,29)
        c,d = point(i+.13,11,24),point(i+1+.13,11,24)
        p.solid(I,[top,c,d,a,b,bottom],[(0,2,1),(1,2,4,3),(3,4,5)],
            (['ffbd38+1','fff07b+1','ff8621+1'][i%3],
             ['ef4b06+1','ff710c+1','ff9704+1'][i%3],
             ['f57909+1','e43506+1','ff8906+1','f85608+1'][i%4]))
    s.rig.mesh(s,gem,p)
    light = s.rig.add('Lock - refraction',4.98,lambda t:root @ at(z=74) @ Matrix.Scale(1+.187*cos(tau*t),4))
    s.rig.light(s,light,127,'762c0c')


def chamber(s):
    shore = [(562,803),(698,798),(763,763),(887,763),(1058,755),(1279,761),(1419,784),(1538,812)]
    bank = [(562,833),(607,855),(696,842),(750,887),(868,941),(978,941),
            (1220,931),(1340,901),(1418,892),(1462,870),(1494,849),(1538,817)]
    holes = [[(695,811),(773,799),(814,804),(809,820),(739,840),(715,839)],
             [(641,849),(689,839),(778,848),(835,867),(801,882),(662,875)],
             [(855,830),(925,823),(1048,831),(1114,848),(1081,860),(918,849),(867,844)],
             [(1327,762),(1343,775),(1290,807),(1345,815),(1426,811),(1464,828),(1560,811),(1553,761)],
             [(1375,887),(1384,865),(1559,876),(1555,913),(1464,912)]]
    axis = [(562,677),(862,653),(1174,627),(1538,686)]
    lake(s,shore,bank,holes,axis,'1c2330',depth=192,pitch=2.3,step=5)
    # A drip from the underside of the overhanging stone starts a ring in the puddle.
    def drop(t):
        f = (t+.59)%1
        q = min(1.,f/.39)
        scale = max(.001,min(1,q*16,(1-q)*34))
        return at(673,941-485-343*q*q,587) @ Matrix.Scale(scale,4)
    d = s.rig.add('Drip',6.82,drop)
    p = Pose()
    p.box(I,(0,0,0),(1.2,5.2,1.3),'a5c4db+1')
    p.box(I,(0,2.4,0),(1.1,2.2,1),'758bab')
    s.rig.mesh(s,d,p)
    # Bats keep to the cool air near the ceiling; a few flecks catch the daylight.
    turn = [(634,694,-423,42,-.22),(787,719,-351,49,-.211),(932,727,-264,66,-.421),
        (1092,663,-188,76,-.353),(1225,682,-122,81,-.12),(1352,765,-8,88,.071),
        (1263,898,46,87,.34),(948,988,72,81,.22),(735,930,3,68,.22),
        (619,841,-65,63,-.23),(479,744,-119,56,-.44),(388,665,-178,47,-.272),
        (381,577,-265,36,-.311),(472,569,-361,36,-.11),(560,639,-444,36,-.07)]
    for i in (0,1):
        def flightpath(t):
            return at(0,27*i,14*i) @ flight(turn,t-.041*i+.021) @ Matrix.Scale(1-.32*i,4)
        root = s.rig.add('Bat '+str(i),18.3,flightpath)
        articulate(s,root,'Pipistrelle '+str(i),lambda p,t:flyer(p,t,True),.478+.075*i,phase=i*.344)
    for i in range(19):
        def drift(t):
            a = (t+.6477*i)%1
            r = max(.001,min(1,a*8,(1-a)*12))*(.64+.354*sin(i*1.234))
            x = 349+124*a+53*sin(i*7.61+a*tau)+9*sin(a*8.74+.94*i)
            return at(x,941-82-231*a,-112+63*sin(i)) @ rz(tau*a) @ Matrix.Scale(r,4)
        dust = s.rig.add('Skylight dust '+str(i),10.85+cos(3.12*i)*3.81,drift)
        p = Pose()
        p.box(I,(0,0,0),(1.23,1.56,1),'77b6ed+1')
        s.rig.mesh(s,dust,p)
        s.rig.light(s,dust,8,'374c66',1.8)


def construct(s):
    seal(s)
    brazier(s,'West brazier',865,550,48,.215)
    brazier(s,'East brazier',1509,539,53,.697)
    chamber(s)
