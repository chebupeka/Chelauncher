"""Ash keep. Stepped spillways, a vein of magma and a wyvern riding the thermals."""
from math import sin,cos,tau,pi,sqrt,asin
from mathutils import Matrix
from props import at,rx,ry,rz,Pose,wyvern
from rig import articulate
from wildlife import flight

I = Matrix.Identity(4)
LAVA = 13


def glow(s,name,x,y,z,radius,shade,cycle=7):
    light = s.rig.add(name,cycle,lambda t:
        at(x,941-y,z) @ Matrix.Scale(radius*(1+.085*sin(t*tau)+.038*sin(3*t*tau)),4))
    s.rig.light(s,light,1,shade)


def ledge(s,name,x,y,z,width,depth,angle,gate=False):
    """Cooled basalt ramparts, with a warm reflected edge either side of the spill."""
    root = at(x,941-y,z) @ ry(angle) @ rx(.103)
    p = Pose()
    p.bevel = .476
    # Take the heavy jambs back into the cliff: broken columns brace each cantilever.
    for i in range(3):
        length = (3-i)*13
        height = width*.82+length*.567
        p.box(root,((i-1)*width*.59,-height*.55,-depth-length*.619),
              (width*.766,height,length*1.408+depth),'33202a')
        p.box(root,((i-1)*width*.59,-height*.29,-depth-length*.432),
              (width*.791,6,length*.872+depth),'532429')
    p.box(root,(0,-7,-depth*.51),(width*1.78,10,depth),'351e20')
    p.box(root,(0,-2,-1),(width*1.46,4,4),'933327')
    for side in (-1,1):
        for i in range(3):
            lip = root @ at(side*(width*.669+i*4),-i*4.74,-depth*.52+i*7)
            h = max(6,(1.41-i*.31)*width)
            p.box(lip,(0,-h*.5,0),(width*.39,h+7,depth-.417*i),'341d29')
            p.box(lip,(0,3.8,0),(width*.41,3,depth+.26),'612c30')
            p.box(lip,(-side*width*.16,4.4,0),(width*.107,2.4,depth+.61),'b73e1bm')
        for n in range(2):
            step = root @ at(side*(width*.615+n*.132),-n*9.671,-4+n*1.86)
            p.box(step,(0,0,6),(width*.343,8,7),'402028')
            p.box(step,(-side*width*.154,.54,9),(width*.061,5.61,1.3),'c74415')
    if gate:
        far = root @ at(z=-depth)
        p.box(far,(0,9,-4),(width*1.67,37,8),'120e18')
        p.box(far,(0,8,1),(width,19,3),'ff5a0e+1')
        p.box(far,(0,19,1),(width*.774,7,3),'df2c08+1')
        for xbar in (-.32,0,.32):
            p.box(far,(xbar*width,13,5),(2.2,15,2),'301319m')
        for side in (-1,1):
            p.box(far,(side*width*.693,15,0),(width*.41,36,13),'38202d')
            p.box(far,(side*width*.693,26,0),(width*.46,9,16),'57222a')
            p.box(far,(side*width*.543,21,0),(width*.35,7,16),'461d25')
            p.box(far,(side*width*.811,24,0),(width*.24,3,17),'a0351a')
        p.box(far,(0,29,0),(width*1.21,12,17),'51202c')
        p.box(far,(0,27,5),(width*.312,16,12),'772b2c')
    s.rig.mesh(s,s.rig.add(name,1,lambda t:I),p,shadow=4,ao=9)


def spill(s,name,start,end,width,length,shade,gate=False):
    x,y,z = start
    u,v = end
    angle = asin((u-x)/length)
    depth = 22 if gate else 17
    ledge(s,name,x,y,z,width,depth,angle,gate)
    s.matrix = at(x,941-y,z) @ ry(angle)
    s.waterfall(0,0,0,width,v-y,length,LAVA,run=depth)
    glow(s,name+' - pool',x,y,z+22,width*4.84,shade,7.636+x*.0009)
    glow(s,name+' - base',u,v,z+length+22,width*5.25,'862004',6.113+width*.107)


def vein(s,name,points,phase,deep=False):
    """The width is measured across the crack. A raised crest catches the glow of the current."""
    s.group(name)
    s.matrix = I
    distance = 0
    code = ('fb45' if deep else 'cf1b')+'%02x'%phase
    for j,((x,y,r),(u,v,w)) in enumerate(zip(points,points[1:])):
        dx,dy = u-x,v-y
        size = sqrt(dx**2+(dy*2.7)**2)
        def section(index,across):
            px,py,rad = points[index]
            ax,ay,_ = points[max(0,index-1)]
            bx,by,_ = points[min(len(points)-1,index+1)]
            tx,ty = bx-ax,(by-ay)*2.7
            scale = sqrt(tx**2+ty**2)
            offset = rad*(across-.5)/scale
            height = rad*.089*(1-(across*2-1)**2)
            return (px+ty*offset,941-py+tx*offset/2.7+height,(py-700)*2.7+tx*offset+52)
        for k in range(8):
            a,b = k/8,(k+1)/8
            f,g = distance/198,(distance+size)/198
            s.quad([section(j,a),section(j+1,a),section(j+1,b),section(j,b)],code,LAVA,[(a,f),(a,g),(b,g),(b,f)])
        distance += size


def construct(s):
    spill(s,'Keep - sluice',(1266,489,-116),(1223,573),21,92,'a42604',True)
    spill(s,'Keep - stair',(1216,575,12),(1177,621),19,72,'872105')
    spill(s,'Keep - arch',(1172,620,113),(1134,706),27,92,'9b2704')
    spill(s,'Keep - chute',(1129,706,228),(1093,798),21,83,'731804')
    spill(s,'Western bank',(724,665,25),(741,710),15.6,61,'942705')
    spill(s,'Western fall',(745,711,119),(771,818),11.2,78,'822004')
    spill(s,'Broken road',(894,626,-91),(924,715),10,72,'6b1903')

    vein(s,'River below the bridge',[(951,713,17),(929,715,21),(936,725,17),(915,737,23),
        (879,744,16),(918,754,18),(943,759,15),(900,770,21),(877,776,13),(906,780,9)],121,True)
    vein(s,'Break in the earth',[(836,822,7),(869,821,9),(882,822,9),(885,828,9),
        (938,832,6),(957,837,7),(950,848,9),(966,854,7),(995,858,6),(1016,864,9),
        (1037,866,4),(1011,874,7),(1008,882,8),(1031,889,6),(1109,901,10),(1122,906,7),
        (1116,915,9),(1117,924,11),(1184,936,12),(1186,945,12)],225)
    glow(s,'Ground - crack',1106,905,734,157,'4c0c03',11.3)

    # A long shallow turn, a pass by the corona, a slower return high above the bridge.
    course = [(696,669,-318,92,-.29),(827,713,-228,107,-.316),(989,765,-122,124,-.233),
        (1139,807,-47,127,-.161),(1298,806,69,134,-.389),(1496,781,153,154,-.508),
        (1685,730,222,164,-.421),(1847,757,239,189,-.144),(1981,846,201,184,.118),
        (1985,1035,-24,172,.477),(1642,1118,-134,147,.334),(1126,1085,-268,132,.059),
        (943,990,-343,108,.091),(794,916,-443,86,.193),(652,837,-506,72,.331),
        (499,763,-556,58,.421),(429,681,-541,54,.397),(497,631,-469,67,-.301)]
    root = s.rig.add('Wyvern - turn over the citadel',42,lambda t:flight(course,t+.022))
    articulate(s,root,'Wyvern',wyvern,7.94,.07)
