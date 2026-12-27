"""Hand-built models in local coordinates. +Y up, +Z towards the lens.
Animation phase runs from 0 to 1, omitting the duplicate last frame.
"""
from math import cos, sin, tau, pi, radians
from mathutils import Matrix, Vector


def at(x=0, y=0, z=0):
    return Matrix.Translation((x, y, z))


def rx(angle):
    return Matrix.Rotation(angle, 4, 'X')


def ry(angle):
    return Matrix.Rotation(angle, 4, 'Y')


def rz(angle):
    return Matrix.Rotation(angle, 4, 'Z')


class Pose:
    def __init__(self):
        self.xyz = []
        self.faces = []
        self.materials = {}
        self.indices = []
        self.bevel = 0

    def solid(self, transform, points, faces, color):
        base = len(self.xyz)
        self.xyz.extend(transform @ Vector(p) for p in points)
        for i, face in enumerate(faces):
            self.faces.append(tuple(base+j for j in face))
            c = color if isinstance(color, str) else color[i % len(color)]
            self.indices.append(self.materials.setdefault(c,len(self.materials)))

    def prism(self, transform, outline, depth, color):
        # Outline is counterclockwise in the xy plane when seen from the camera.
        n = len(outline)
        points = [(x,y,z) for z in (-depth/2,depth/2) for x,y in outline]
        sides = [(i,(i+1)%n,n+(i+1)%n,n+i) for i in range(n)]
        self.solid(transform, points, [tuple(reversed(range(n))),tuple(range(n,2*n)),*sides], color)

    def box(self, transform, center, size, color):
        x,y,d = (v/2 for v in size)
        self.prism(transform @ at(*center), [(-x,-y),(x,-y),(x,y),(-x,y)], 2*d, color)

    def drum(self, transform, radius, depth, sides, color):
        self.prism(transform, [(radius*cos(tau*i/sides),radius*sin(tau*i/sides))
                               for i in range(sides)], depth, color)

    def rim(self, transform, outer, inner, depth, segments, color):
        a = pi/segments
        points = [(r*cos(a),r*sin(t)) for r,t in ((inner,-a),(outer,-a),(outer,a),(inner,a))]
        for i in range(segments):
            self.prism(transform @ rz(tau*i/segments), points, depth, color)


def wheel(p, t):
    # Water hits the paddles on the left. With a 12-fold hub, only 30° is needed per loop.
    p.bevel = .004
    root = ry(.54) @ rx(-.055) @ rz(t*tau/12)
    p.drum(root, .205, .45, 24, '5c2c14')
    p.drum(root @ at(z=.237), .181,.063,24,'d49b44m')
    p.drum(root @ at(z=.295), .126,.143,12,'562512m')
    p.drum(root @ at(z=.373), .083,.025,12,'d48b39m')
    for z in (-.136,.136):
        p.rim(root @ at(z=z), .853, .743, .074, 36,'ab6224')
        p.rim(root @ at(z=z), .873, .845, .089, 36,'e2993dm')
        p.rim(root @ at(z=z), .755, .738, .084, 36,'643119m')
    for i in range(12):
        arm = root @ rz(tau*i/12)
        p.box(arm,(0,.516,.103),(.094,.66,.095),'914817')
        p.box(arm,(0,.516,-.115),(.087,.65,.085),'673018')
        p.box(arm,(0,.78,.181),(.122,.159,.02),'be772cm')
        p.box(arm,(0,.55,.153),(.068,.27,.012),'703211')
        for r in (.216,.359,.728,.812):
            p.drum(arm @ at(0,r,.2 if r>.7 else .166),.017,.02,6,'f8be5fm')
        for step in (0, 1):
            blade = arm @ rz(step*pi/12) @ at(0,.825,0) @ rz(.13)
            p.box(blade,(0,0,0),(.05,.178,.378),'793617')
            p.box(blade,(0,.074,0),(.061,.036,.397),'db8b38m')


def cog(p, t):
    p.bevel = .006
    root = ry(.255) @ rx(-.056) @ rz(t*tau/6)
    p.rim(root, .795, .62, .16, 36, 'ecb353m')
    p.rim(root @ at(z=.085), .645, .604, .038, 36, 'ffa145m')
    p.rim(root @ at(z=.1), .79, .75, .035, 36, 'ffdb75m')
    p.drum(root,.262,.196,12,'a96428m')
    p.drum(root @ at(z=.102),.2,.057,12,'ffc256m')
    p.drum(root @ at(z=.14),.106,.102,6,'4e2313m')
    for i in range(18):
        arm = root @ rz(tau*i/18)
        p.box(arm,(0,.841,0),(.126,.184,.146),'f7bd4cm')
        if not i%3:
            p.box(arm,(0,.446,0),(.114,.466,.083),'ce8136m')
            p.drum(arm @ at(0,.695,.088),.037,.04,8,'8d421bm')


def sails(p, t):
    p.bevel = .003
    # The sails are pitched on a common shaft and have equal swept areas.
    hub = Matrix.Scale(.969, 4) @ ry(-.225) @ rx(.116) @ rz(-pi/4 - t*pi/2)
    p.drum(hub,.103,.288,12,'6a3616')
    p.box(hub,(0,0,.108),(.161,.161,.119),'582810')
    p.box(hub,(0,0,.175),(.119,.119,.022),'db8d35m')
    p.box(hub,(0,0,.195),(.069,.069,.02),'6f3712m')
    for i in range(4):
        arm = hub @ rz(pi*i/2) @ ry(-.22)
        p.box(arm,(0,.515,0),(.046,.91,.048),'7d3816')
        p.box(arm,(-.011,.533,.026),(.009,.861,.007),'ef9d4c')
        p.box(arm @ rz(.22),(0,.578,-.015),(.024,.732,.029),'88461a')
        for j in range(6):
            y = .264 + j * .112
            p.prism(arm @ at(z=-.008), [(-y*.217,y),(-.019,y),(-.019,y+.11),(-(y+.11)*.217,y+.11)],
                    .012, ('f4c27a+0.22','ffe4b2+0.26','ffe7bb+0.32')[j%3])
            p.box(arm,(-y*.118,y,.012),(.225*y+.067,.016,.018),'a5551f')
            p.box(arm,(0,y,.033),(.049,.016,.014),'d69242m')
        p.box(arm,(-.104,.933,.012),(.286,.029,.032),'713817')
        p.box(arm,(0,.912,.033),(.066,.065,.028),'4a2512m')
        p.box(arm,(0,.912,.055),(.03,.03,.021),'e89546m')


def crystal(p, t):
    turn = tau * t
    root = ry(turn)
    # Crown and pavilion, with a second layer of bright facet edges.
    cuts = [(0,.305,0),(0,-.305,0)]
    for y,offset in ((.086,0),(-.088,.21)):
        cuts += [(.154*cos(i*tau/8+offset),y,.154*sin(i*tau/8+offset)) for i in range(8)]
    for i in range(8):
        a,b = 2+i, 2+(i+1)%8
        p.solid(root,cuts,[(0,b,a),(a,b,a+8),(b,b+8,a+8),(1,a+8,b+8)],
                ('efa5ff+0.9','bd46ff+1.1','8721ea+0.9','ec6bff+1.1'))
        v = Vector(cuts[a])
        d = Vector(cuts[0]) - v
        p.box(root @ at(*(v+d/2)) @ d.to_track_quat('Y','Z').to_matrix().to_4x4(),
              (0,0,0), (.009,d.length,.009),'ffeeff+2')
    ring = rz(.19) @ rx(1.38)
    p.rim(ring,.846,.837,.009,80,'ffbc66+1.4')
    for i in range(4):
        star = ring @ rz(turn+i*pi/2) @ at(.842,0,0) @ ry(turn*2)
        p.box(star,(0,0,0),(.049,.049,.049),'ffe7b0+3')
        p.box(star,(0,0,0),(.014,.014,.183),'ffd078+2')


def sentinel(p, t):
    # Maintenance drone. Twin counter-rotating impellers and illuminated thrusters.
    p.bevel = .008
    k = tau*t
    body = ry(-.32+.34*sin(k)) @ rx(-.19+.106*cos(k)) @ rz(.08*cos(k))
    p.box(body,(0,0,0),(.76,.489,.6),'253a50m')
    p.box(body,(0,.229,0),(.614,.151,.575),'e8edf0')
    p.box(body,(0,-.231,0),(.54,.117,.511),'a9b5b8')
    p.box(body,(0,0,.309),(.673,.264,.049),'061525')
    p.drum(body @ at(0,.01,.356),.166,.093,12,'647b93m')
    p.drum(body @ at(0,.01,.411),.131,.046,12,'0c2036')
    p.drum(body @ at(0,.01,.438),.093,.036,10,'30e6ff+2.8')
    p.drum(body @ at(-.021,.031,.459),.048,.021,10,'e9ffff+4')
    for side in (-1,1):
        for j in range(3):
            p.box(body @ at(side*(.208+.044*j),-.021,.338) @ rz(-.293),
                  (0,0,0),(.021,.11,.015),'e49d1e' if j!=1 else 'ffd064')
        p.box(body,(side*.235,.225,.287),(.106,.02,.018),'0396af+1')
        p.box(body,(side*.403,.028,0),(.113,.313,.529),'ef7520')
        p.box(body,(side*.545,0,0),(.251,.089,.148),'2b445cm')
        p.box(body,(side*.245,.3,0),(.05,.18,.05),'bfc6da')
        p.box(body,(side*.25,.407,0),(.062,.066,.062),'ff6821+1.1')
        turbine = body @ at(side*.66,-.039,0) @ rx(pi/2)
        p.drum(turbine,.146,.299,10,'b1c8d1m')
        p.drum(turbine @ at(z=.056),.157,.056,12,'2c4c6am')
        p.drum(turbine @ at(z=.103),.153,.028,12,'ff9412')
        p.drum(turbine @ at(z=-.181),.061,.055,12,'dfa253m')
        p.drum(turbine @ at(z=.15),.119,.09,10,'0bbdff+3')
        p.drum(turbine @ at(z=.25+.024*sin(k*6)),.053,.13,10,'afffff+2')
        p.rim(turbine @ at(z=-.117),.258,.217,.092,16,'e6eeff')
        p.rim(turbine @ at(z=-.12),.265,.253,.057,16,'2d475cm')
        for i in range(3):
            rotor = turbine @ at(z=-.148) @ rz(k*side*5+tau*i/3)
            p.box(rotor,(.117,0,0),(.188,.052,.021),'18354a')
            p.box(rotor,(.183,0,0),(.029,.053,.022),'ff991e')


def satellite(p, t):
    p.bevel = .004
    k = t*tau
    root = rz(-.32+.11*cos(k)) @ ry(.24*sin(k)) @ rx(-.16+.11*sin(k))
    p.drum(root, .181,.514,8,'f0a526m')
    p.drum(root @ at(z=.203),.193,.086,8,'dadfefm')
    p.drum(root @ at(z=.27),.13,.124,8,'303751m')
    p.drum(root @ at(z=.339),.076,.031,10,'4bbcff+2.4')
    p.drum(root @ at(z=-.28),.152,.1,12,'f8f6e8m')
    p.box(root,(0,.18,0),(.085,.325,.059),'d4d7e4')
    dish = root @ at(0,.293,0) @ ry(.52*cos(k)) @ rx(-1.26)
    p.drum(dish,.148,.046,12,'fdfbf4m')
    p.rim(dish @ at(z=.033),.159,.144,.035,12,'e6f4ffm')
    p.drum(dish @ at(z=.078),.016,.139,6,'ffd249')
    p.drum(dish @ at(z=.151),.03,.026,8,'ff5326+3')
    for side in (-1,1):
        p.box(root,(.215*side,0,0),(.207,.05,.058),'ffbb58m')
        p.box(root,(.116*side,-.23,-.047),(.021,.307,.019),'d4e5e9m')
        wing = root @ at(.585*side,0,0) @ rx(k)
        p.box(wing,(0,0,0),(.61,.35,.027),'b0c9d6m')
        for col in range(5):
            for row in range(3):
                p.box(wing,((col-2)*.116,(row-1)*.106,0),(.107,.098,.034),
                      ['233976m','305eabm'][(col+row)%2])


def airship(p, t, shell=False):
    # A ribbed zeppelin with a suspended cabin, tail fins and a propeller.
    k = tau*t
    body = Matrix.Identity(4) if shell else ry(-.32+.045*sin(k)) @ rz(.06+.027*sin(k)) @ rx(-.18)
    profile = [(-.83,.083),(-.74,.184),(-.56,.297),(-.33,.362),
               (.12,.389),(.42,.348),(.637,.242),(.737,.122),(.763,.056)]
    for j in range(len(profile)-1):
        a,b = profile[j:j+2]
        for i in range(16):
            panel = body @ rx(tau*i/16)
            # Faceted envelope with longitudinal silk panels.
            pts = [(x,r*cos(angle),r*sin(angle)) for x,r,angle in
                   ((*a,0),(*a,pi/8),(*b,pi/8),(*b,0))]
            p.solid(panel,pts,[(0,1,2,3)],'ad3130' if i%4 in (0,3) else 'ffebb0')
        p.rim(body @ at(b[0],0,0) @ ry(pi/2), b[1]+.009, b[1]-.02, .021, 16, 'ac6332m')
    for s in (-1,1):
        p.prism(body @ at(-.682,0,0) @ rx(pi if s==1 else 0),
                [(-.123,.059),(.172,.202),(-.12,.392),(-.189,.392)],.068,'a12f26')
        p.box(body,(-.762,s*.298,0),(.129,.022,.074),'f7b249')
        p.box(body @ at(.08+s*.226,-.393,.114) @ rz(-s*.36),(0,0,0),(.021,.356,.019),'53251a')
    p.drum(body @ at(.763) @ ry(pi/2),.081,.047,12,'f1a652m')
    p.box(body,(.071,-.511,.044),(.548,.166,.201),'582d20')
    p.box(body,(.071,-.46,.044),(.56,.034,.215),'f1a652m')
    p.box(body,(.071,-.588,.044),(.426,.124,.161),'a55e34')
    for i in range(4):
        p.box(body,(-.102+i*.111,-.531,.152),(.071,.058,.015),'ffcd66+1.6')
    if shell:
        return
    rotor = body @ at(-.841) @ rx(4*k)
    p.drum(rotor @ ry(pi/2),.084,.093,10,'7b4a22')
    p.box(rotor,(-.061,0,0),(.028,.469,.056),'653c20')


def moth(p, t):
    # Four independent wing hinges and tiny luminous eyespots.
    root = ry(-.35) @ rx(.31) @ rz(-.38+.079*sin(t*tau))
    p.box(root,(0,.02,0),(.093,.769,.079),'273450')
    for side in (-1,1):
        p.box(root @ at(0,.35,0) @ rz(side*.47),(0,.164,0),(.023,.321,.03),'94fcff+1')
        wing = root @ ry(-side*(.56+.69*cos(tau*t))) @ ry(pi if side<0 else 0)
        fore = [(0,.084),(.235,-.105),(.649,.035),(.85,.355),(.85,.569),(.62,.589),(.214,.334)]
        hind = [(.021,-.085),(.345,-.53),(.582,-.436),(.648,-.209),(.549,-.054)]
        for shape in (hind,fore):
            p.prism(wing,shape,.026,'122344')
            p.prism(wing,[(.9*x,.84*y) for x,y in shape],.044,'218ecb+0.9')
            p.prism(wing,[(.76*x,.65*y) for x,y in shape],.055,'4fe3ff+1.2')
        p.box(wing,(.529,.201,0),(.114,.1,.071),'e0ffff+2')
        p.box(wing,(.32,-.21,0),(.073,.092,.084),'e0ffff+1.6')


def flyer(p, t, bat=False):
    a = tau*t
    root = rz(.03*cos(a)) @ ry(-.25) @ rx(-.2)
    dark = '201532' if bat else '273a50'
    p.box(root,(0,0,0),(.553,.18,.213),dark)
    p.box(root,(.28,.071,0),(.213,.19,.191),dark)
    if not bat:
        p.box(root,(.42,.054,0),(.114,.075,.09),'d48d44')
        p.box(root,(.06,-.082,.041),(.405,.092,.16),'fffbec')
    for s in (-1,1):
        hand = root @ rx(-s*(.78*cos(a)+.11))
        if bat:
            p.box(root,(.26,.19,s*.079),(.052,.154,.052),dark)
            p.box(root,(.326,.083,s*.102),(.032,.026,.026),'ff7327+2')
        else:
            p.box(root @ ry(s*.25),(-.328,0,0),(.332,.05,.083),dark)
        outer = hand @ at(0,0,s*.392) @ rx(-s*(.69*cos(a-.92)))
        p.box(hand,(0,0,s*.209),(.322,.076,.422),dark)
        for i in range(5):
            p.box(outer,(-.09*i-.012,.008,s*(.092+.101*i)),
                  (.309-i*.05+(i%2*.072 if bat else 0),.059,.118),dark)


def wyvern(p, t):
    # Side-on ash wyvern, shoulders lead the bend in the wing fingers.
    a = tau*t
    p.bevel = .0022
    body = Matrix.Scale(.923,4) @ ry(-.074+.029*sin(a)) @ rx(-.124) @ rz(.036*sin(a-.25))
    skin, bone, membrane = '321c2b','6d2c30','9d2725'
    effort = .24+.76*(.5+.5*cos(a-.4))**1.7
    stroke = 3*a + .146*sin(3*a)
    p.box(body,(0,0,0),(.46,.13,.142),skin)
    p.box(body,(.104,0,0),(.253,.177,.175),skin)
    for i in range(-2,3):
        p.box(body @ at(i*.081,.089,0) @ rz(.482),(0,.021,0),(.036,.088,.036),bone)
        p.box(body @ at(i*.081,-.064,0) @ rz(.074),(0,-.013,0),(.072,.041,.087),'914a38')
        p.box(body @ at(i*.081,.106,0) @ rz(.482),(-.012,.051,0),(.021,.028,.023),'e66828')
    tail = body @ at(-.191,0,0)
    for i in range(10):
        w = .108-.008*i
        tail = tail @ rz(.091*sin(a-.46*i))
        p.box(tail,(-.034,0,0),(.089,w,w),skin)
        tail = tail @ at(-.075)
        if i%2==0:
            p.box(tail @ at(y=w*.5) @ rz(.433),(0,.018,0),(.028,.052,.025),bone)
    p.prism(tail,[(-.126,0),(-.035,-.054),(.016,0),(-.035,.053)],.035,'b03923')
    p.prism(tail,[(-.092,0),(-.032,-.023),(0,0),(-.032,.023)],.037,'ff8932+1')
    head = body @ at(.185,.021,0) @ rz(.397+.045*cos(a))
    p.box(head,(.141,0,0),(.319,.095,.102),skin)
    head = head @ at(.301) @ rz(-.53)
    p.box(head,(.067,0,0),(.199,.123,.123),skin)
    p.box(head,(.182,-.034,0),(.168,.067,.095),skin)
    p.box(head,(.161,-.074,0),(.178,.019,.083),'e85123+1.5')
    p.box(head,(.162,-.093,0),(.192,.027,.093),skin)
    for s in (-1,1):
        p.box(head,(.109,.011,s*.063),(.047,.021,.009),'ffe167+3')
        p.box(head @ rz(-.442),(-.035,.053,s*.045),(.191,.035,.027),'e79251')
        leg = body @ at(-.099,-.044,s*.069) @ rz(.66+.1*sin(a))
        p.box(leg,(-.072,0,0),(.163,.069,.061),skin)
        p.box(leg @ at(-.14) @ rz(-1.89),(0,-.061,0),(.036,.131,.042),skin)
        p.box(leg @ at(-.14) @ rz(-1.89),(.021,-.131,0),(.08,.028,.034),bone)
        wing = body @ at(.113,.06,s*.048) @ rx(-s*(.194+.772*effort*cos(stroke)))
        bend = wing @ at(.039,0,s*.394) @ rx(-s*(.175+.681*effort*cos(stroke-.96)))
        p.box(wing @ ry(s*.102),(0,0,s*.194),(.043,.047,.427),bone)
        def sail(basis,outline,color,thick=.018):
            p.prism(basis @ rx(s*pi/2),outline,thick,color)
        sail(wing,[(-.296,0),(.002,0),(.044,.397),(-.313,.397),(-.251,.267)],membrane)
        # Three folding membranes span four finger bones.
        tips = [(.039,.015),(-.057,.365),(-.276,.612),(-.347,.628),(-.319,.541),
                (-.426,.352),(-.516,.36),(-.431,.254),(-.421,.176),(-.508,.081),(-.326,.095),(-.29,-.012)]
        sail(bend,tips,'932023')
        sail(bend,[(.023,.008),(-.057,.349),(-.266,.584),(-.171,.254)],'bd3831',.021)
        sail(bend,[(-.176,.241),(-.307,.502),(-.422,.354),(-.173,.093)],'842128',.022)
        for x,y in [(-.263,.605),(-.503,.349),(-.49,.082),(-.298,-.014)]:
            sail(bend,[(0,-.016),(.022,.019),(x,y+.01),(x-.013,y-.019)],bone,.029)
        sail(bend,[(0,0),(.05,-.012),(.053,.21),(-.037,.388),(-.341,.623),
                   (-.096,.339),(.003,.166)],skin,.043)
        p.box(bend @ ry(s*.35),(.042,0,.015),(.055,.058,.081),'bc6b39')
        p.box(bend @ ry(s*.35),(.081,0,.013),(.047,.031,.033),'ffbb69')



def plasma(p, t):
    # Rings on orthogonal gimbals. Each lights the core and its opposing segments.
    p.bevel = .002
    turn = t*tau
    for i in (0,1):
        hoop = rz(.38*cos(turn+i*pi)) @ rx(1.44+.29*sin(turn+i*pi)) @ rz((-1)**i * turn)
        r = .827-i*.174
        p.rim(hoop,r,r-.033,.024,48,'17ceff+2.7')
        for j in range(8):
            shoe = hoop @ rz(j*pi/4) @ at(0,r,0)
            p.box(shoe,(0,0,0),(.231,.086,.084),'386587m')
            p.box(shoe,(0,.047,0),(.162,.021,.047),'a7faff+4')
            p.box(shoe,(0,0,.048),(.182,.033,.016),'31dfff+2')


def glow(p, t):
    p.solid(at(), [(-.98,-.98,0),(.98,-.98,0),(.98,.98,0),(-.98,.98,0)],
            [(0,1,2,3)], 'ffffff+2@halo')


def smoke(p, t):
    # Three overlapping wisps: warm updraft at the base, wind shearing the top.
    for i in range(18):
        u = (t + i * 7 / 18) % 1
        radius = (.087 + u*.31) * (.77+.19*cos(i*7.8))
        x = -.49 + .887*u**1.67 + (.07+u*.14)*sin(u*7+i*2.7)
        y = -.915 + 1.674*u
        opacity = max(.03, 1-u**1.18)
        p.box(at(x,y,.08*cos(i*15)) @ rz(.18*sin(4*u+i)) @ ry(i+u*.46),
              (0,0,0),(radius,radius,radius), ('dbe5ed' if i%2 else 'bfcad6')+f'+0.28@{opacity:.1f}')


def fire(p, t):
    # Pixel flames with separate hotter cores.
    for i in range(23):
        u = (t*(i%2+1) + i*11/23) % 1
        x = .55*(1-.63*u)*sin(i*1.76) + .21*u*sin(8*u+i)
        y = -.812 + u*(1.60-.52*abs(sin(i*1.76)))
        w = (.44-.366*u)*(.81+.14*sin(i*1.06))
        color = 'ffe764+2' if u < .31 else 'ff9119+1.6' if u < .56 else 'fb5110+1'
        p.box(at(x,y,.071*cos(i*3)) @ ry(tau*u+i), (0,0,0), (w,w*1.26,w),color)
    for i in range(9):
        u = (t*2+i/9)%1
        p.box(at(.345*sin(i+u),-.746+u*.73,.267), (0,0,0),
              (.185*(1-u),.238*(1-u),.125),'ffea8b+4')


def ripple(p, t):
    # Narrow arcs on the surface, projected from a shallow angle.
    for phase in (0,.46):
        u = (phase+t)%1
        radius = .112 + .815*u
        ring = rx(1.43) @ ry(.02*sin(u*tau))
        for i in range(40):
            if (i%10 in (0,1,2)) or (i%7 == 0):
                continue
            p.box(ring @ rz(tau*i/40),(0,radius,0),(.16*radius,.028,.012),
                  f'eeffff+1@{min(1, u*5, (1-u)*2):.1f}')


def cascade(p,t):
    # Small highlights accelerating with the falling water. The flow itself is in the plate.
    for i in range(29):
        u = (t*(1+i%2) + 13*i/29)%1
        x = .837*sin(i*8.15)
        y = 3.64 - 7.24*(.32*u+.68*u*u)
        p.box(at(x,y,0), (0,0,0), (.074+i%4*.023,.091+u*.561,.022),
              f'dfffff+1.2@{min(.91, u*6,(1-u)*8):.1f}')


def spray(p, t):
    for i in range(32):
        u = (2*t+i*13/32)%1
        x = (.296+.497*u)*cos(i*3.94)
        h = .46+.447*sin(i*.88)
        y = -.45 + 4*u*(1-u)*h
        size = .034 + .05*(1-u)
        p.box(at(x,y,.29*sin(i*1.7)) @ ry(.77*i+t*tau),
              (0,0,0),(size,size,size),'c1eaff+1.1')


def spark(p,t):
    p.box(at(),(0,0,0),(.604,.604,.604),'ffffff+1.2')
    for radius in (.14,.32,.78):
        for i in (0,1):
            p.box(rz(i*pi/2),(0,0,0),(.05/radius,radius*2,.03),'ffffff+2')


def bolt(p,t):
    # Articulated fork of electricity. A short flash is timed by its own track.
    k = round(t*16)
    for strand in range(2):
        pts = [Vector((-0.894+.123*i,.39-.058*i+sin(i*16.3+k*7.6+strand)*.114,0)) for i in range(15)]
        for a,b in zip(pts,pts[1:]):
            d = b-a
            p.box(at(*((a+b)/2)) @ d.to_track_quat('X','Z').to_matrix().to_4x4(),
                  (0,0,0),(d.length+.022,.025 if strand==0 else .015,.024),'69faff+2.7')


def controls(p,t):
    """Three rows. Bevelled obsidian key, two cast-silver utility symbols, focus rim."""
    plate = Matrix.Scale(1/448,4)
    row = round(t*3)
    p.bevel = .00135
    if row==1:
        # A globe on the first tile. Torus sections on the same shallow plane keep
        # longitude and latitude readable at high GUI scales.
        g = plate @ at(-400,0,0)
        p.rim(g,31,26,3.8,24,'e0edff+0.38')
        p.rim(g @ Matrix.Diagonal((.495,1,1,1)),28.6,21.5,2.1,24,'d8edff+0.33')
        p.box(g,(0,0,2),(55,4,3.55),'daeaff+0.39')
        for side in (-1,1):
            p.box(g,(0,side*14,2),(48,3.54,3.55),'daeaff+0.39')
        a = plate @ at(-304,0,0)
        p.drum(a @ at(0,22,0),8.65,4.4,16,'edf3ff+0.35')
        p.box(a,(0,-.3,1),(12.3,22,6),'ecf5ff+0.36')
        for s in (-1,1):
            p.box(a @ at(0,6,0) @ rz(.132*s),(s*13,1,0),(30,7.16,4.7),'edf5ff+0.37')
            p.box(a @ at(0,-6,0) @ rz(.431*s),(s*2,-11.4,0),(8.44,26,4.5),'ecf5ff+0.36')
        # A tapered metal line and a faceted diamond. Two mirrored casts flank the motto.
        for hand,x in ((-1,-89),(1,83)):
            motif = plate @ at(x,0,0) @ ry(pi if hand<0 else 0)
            p.box(motif,(55,0,0),(113,6,3),'edf6ff+0.52')
            p.box(motif,(127,0,0),(26,3,3),'cbdbea+0.32')
            p.box(motif @ rz(pi/4),(0,0,1),(32,32,8),'1a202e')
            p.box(motif @ rz(pi/4),(0,0,5),(26,26,6),'fffbea+0.86')
            p.box(motif @ rz(pi/4),(0,0,-5),(26,26,6),'fffbea+0.86')
            p.box(motif @ at(44,0,0) @ rz(pi/4),(0,0,0),(12,12,8),'ffffff+0.52')
        return
    if row==2:
        for side in (-1,1):
            p.box(plate,(0,side*40,1),(879,4,3),'ffffff+1.5')
            p.box(plate,(side*438,0,1),(4,84,3),'ffffff+1.5')
        return
    p.box(plate,(0,0,0),(888,90,7),'060911')
    p.box(plate,(0,.6,3.6),(880,80,6),'697489')
    p.box(plate,(0,-1.7,6.6),(874,75,5),'252e42')
    p.box(plate,(0,-2.4,9.3),(868,65,3),'1b2537')
    p.box(plate,(0,35.8,9),(866,3.4,4),'818c9d')
    p.box(plate,(0,-34.2,10),(868,4.6,4),'101929')
    for s in (-1,1):
        p.box(plate,(436*s,-2,9),(4.5,71,4),'323c4b')
        for d in (-1,1):
            p.box(plate,(428*s,31*d,11),(12,4,4),'7c8a9a')
            p.box(plate,(433*s,25*d,11),(4,12,4),'7c8a9a')


# Cell width/height, columns/rows, key lighting and pose.
ASSETS = {
    'controls': (896, 96, 1, 3, 'day', controls),
    'wheel': (320, 336, 6, 6, 'ember', wheel),
    'cog': (144, 144, 6, 6, 'ember', cog),
    'sails': (384, 384, 8, 8, 'ember', sails),
    'crystal': (240, 104, 8, 8, 'night', crystal),
    'sentinel': (176, 112, 6, 6, 'night', sentinel),
    'satellite': (180, 122, 8, 8, 'night', satellite),
    'airship': (220, 160, 6, 6, 'day', airship),
    'moth': (94, 86, 6, 4, 'night', moth),
    'swallow': (72, 72, 4, 5, 'day', flyer),
    'bat': (80, 80, 4, 5, 'dusk', lambda p,t: flyer(p,t,True)),
    'wyvern': (224, 214, 6, 6, 'dusk', wyvern),
    'plasma': (204, 144, 8, 8, 'night', plasma),
    'glow': (112,112,1,1,'fx',glow),
    'smoke': (128,128,6,6,'day',smoke),
    'fire': (104,120,6,6,'fx',fire),
    'ripple': (168,48,6,6,'fx',ripple),
    'cascade': (36,144,6,6,'fx',cascade),
    'spray': (132,72,6,6,'fx',spray),
    'spark': (36,36,1,1,'fx',spark),
    'bolt': (132,84,4,4,'fx',bolt),
}
