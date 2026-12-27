"""The Hanging Gardens: editable Blender blocks, grouped by object and depth."""
from math import cos,sin,pi,atan2,sqrt
from mathutils import Matrix
from props import at,rx,ry,rz

LEAF,GOLD,LIGHT,NEAR,GRASS = 1,2,3,4,5
MARBLE = ['ffe9c9','fff8f1','e9e3dd','eddfbf','f7e9d8']
BRASS, TRIM, COPPER = 'ffbd31','ffdf65','bd6922'
TILES = ['dda12a','f6b432','c98523','e59618','ffb62c','eb9318']


def pier(s,x,y,z,h,r=.825):
    b = s.box
    b(x,y+h/2,z,r,h,r,'fff4de')
    for side in (-1,1):
        for d in (-.24,.24):
            b(x+d*r,y+h/2,z+side*r*.5,r*.14,h*.81,r*.102,'ead5be')
        b(x+side*r*.5,y+h/2,z,r*.103,h*.81,r*.22,'eee1c5')
    for dy,width,height,code in [(0,1.58,.29,'ece8db'),(.29,1.29,.21,TRIM),
                                 (.61,1.15,.12,BRASS),(h-.45,1.19,.13,BRASS),
                                 (h-.24,1.38,.26,'ffecc2'),(h,1.64,.24,BRASS)]:
        b(x,y+dy,z,width*r,height,r*width,code,GOLD if code in (BRASS,TRIM) else 0)


def roof(s,x,y,z,half,deep):
    b = s.box
    b(x,y-.16,z,half*2-.36,.4,deep*2-.35,'fff8dc')
    b(x,y,z,half*2+.34,.22,deep*2+.21,COPPER,GOLD)
    b(x,y+.24,z,half*2+.68,.26,deep*2+.51,BRASS,GOLD)
    count = int(half*2)
    for i in range(count):
        lift = y+.4+i*.223
        width = half-i*.50
        b(x,lift,z,width*2,.24,deep*2,'f6d5a5')
        for side in (-1,1):
            b(x+side*(width-.23),lift+.12,z,.54,.24,2*deep+.42,s.rng.choice(TILES),GOLD)
            b(x+side*(width-.23),lift+.22,z+deep+.34,.51,.23,.55,TRIM,GOLD)
            b(x+side*(width-.24),lift+.12,z+deep+.57,.51,.075,.11,COPPER,GOLD)
        if i%2==0:
            b(x,lift+.31,z+deep+.31,.29,.26,.38,BRASS,GOLD)
    peak = y+count*.223+.52
    b(x,peak,z,.61,.41,deep*2+.48,BRASS,GOLD)
    for i in (-1,0,1):
        b(x,peak+.35,z+i*deep,.33,.79,.33,TRIM,GOLD)
        b(x,peak+.77,z+i*deep,.41,.21,.41,BRASS,GOLD)
        b(x,peak+1.01,z+i*deep,.17,.45,.17,TRIM,GOLD)
    for i in range(-int(half),int(half)):
        b(x+i+.5,y-.48,z+deep-.21,.22,.46,.36,BRASS,GOLD)
    root = s.matrix
    s.matrix = root @ at(x,y+half*.204+.23,z+deep+.084) @ rz(pi/4)
    for scale,depth,code in [(1.26,.092,COPPER),(.94,.15,TRIM),(.61,.183,'0ccae0')]:
        size=half/6*scale
        b(0,0,0,size,size,depth,code,LIGHT if size<.72 else GOLD)
    s.matrix = root


def hall(s,x,y,z,w,d,h):
    b = s.box
    b(x,y+.02,z,2*w,.39,2*d,'faeedf')
    b(x,y+h/2,z-.57,2*w-3.78,h,2*d-3,'cf9664')
    b(x,y+h*.54,z+d-2,2*w-3.85,h*.81,.38,'815331')
    for side in (-1,1):
        for i in range(3):
            pier(s,x+side*(w-1.11),y,z+(d-.85)*(1-i),h,.825)
        for dx in (1.69,3.54):
            if dx<w-1.56:
                pier(s,x+dx*side,y,z+d-.85,h)
        b(x+side*.718,y+h*.4,z+d-1.71,1.336,h*.8,.32,'763a24')
        for k in (.2,.58,1.23):
            b(x+side*k,y+h*.4,z+d-1.45,.086,h*.78,.081,TRIM,GOLD)
        for k in (.12,.44,.69):
            b(x+side*.715,y+h*k,z+d-1.42,1.33,.16,.101,BRASS,GOLD)
        b(x+side*2.56,y+h*.55,z+d-1.62,.91,h*.577,.29,'ffce57',LIGHT)
    roof(s,x,y+h+.32,z,w+.23,d+.18)


def temple(s):
    s.group('Temple - terraces and stairs')
    b = s.box
    for i in range(7):
        b(.35,.25+i*.52,-3.15,30.5-i*.84,.65,19.5-.62*i,s.rng.choice(MARBLE))
    for k in range(17):
        b(.15,.16+k*.259,12.9-.557*k,6.74,.345,.739,'fff4de')
        for side in (-1,1):
            b(.15+3.46*side,.36+k*.259,12.9-.557*k,.369,.56,.63,BRASS if k%4==0 else 'dfc99e')
    s.group('Temple - golden sanctuary')
    hall(s,.19,4.2,-1.58,6.55,5.75,7)
    s.group('Temple - bell tower')
    hall(s,1.15,13.43,-5.11,4.45,3.72,4.43)
    b(1.15,21.03,-4.88,.41,2.46,.41,BRASS,GOLD)
    b(1.15,22.46,-4.88,.715,.718,.715,TRIM,GOLD)
    b(1.15,23.21,-4.88,.194,.96,.194,'fff4b0',LIGHT)
    for side in (-1,1):
        s.group('Temple - side arcade '+str(side))
        x = side*9.39
        hall(s,x,3.27,-4.93,4.46,3.96,4.67)
        for i in range(5):
            pier(s,side*(4.84+2.06*i),1.35,7.23,2.67,.445)
        b(8.97*side,4.18,7.23,9.23,.33,.94,'fbe4c2')
        b(8.97*side,4.42,7.23,9.3,.24,1.12,TRIM,GOLD)
        for i in range(9):
            b(side*(4.89+1.03*i),4.74,7.23,.35,.485,.35,'fff2bf')
        b(8.97*side,4.96,7.23,9.3,.16,.438,BRASS,GOLD)
        for j in range(3):
            b(3.82*side,1.45+j*1.1,11.3-j*2.4,.74,1.78,.74,'fef7df')
            b(3.82*side,2.34+j*1.1,11.3-j*2.4,.81,.21,.81,BRASS,GOLD)
            b(3.82*side,2.83+j*1.1,11.3-j*2.4,.48,.77,.48,'ffc256',LIGHT)
            b(3.82*side,3.25+j*1.1,11.3-j*2.4,.73,.11,.73,BRASS,GOLD)


def cypress(s,x,z,h):
    b = s.box
    b(x,h*.38,z,.48,h*.78,.48,'673c2a')
    for i in range(6):
        span = h*(.238-.029*i)
        b(x,(.235+i*.134)*h,z,span,h*.165,span,
          s.rng.choice(['136142','2c7d39','247440','236837','315b26']),LEAF)
        b(x+.12,(.277+i*.134)*h,z-.09,span*1.1,h*.089,span*.78,'479734',LEAF)


def sakura(s,x,y,z,scale):
    b = s.box
    root = s.matrix
    s.matrix = root @ at(x,y,z) @ Matrix.Scale(scale,4)
    for i in range(6):
        b(.15*i,.69+i*1.19,0,1.56-i*.12,1.32,1.53-i*.09,'653123')
        b(.15*i-.74,.69+i*1.19,.25,.19,1.22,.61,'482335')
    for dx,dz,dy in [(-4,1,6),(-2,-2.5,8),(2,-2,7),(4.5,1.8,6),(2.3,1,8.5),(-1,3.8,6.6)]:
        for i in range(5):
            f = i*.215
            b(.56+f*dx,3.68+f*(dy-3.68),f*dz,1.36-.144*i,1.07,1.44-.118*i,'5f2d29')
        for j in range(29):
            sx,sz = s.rng.uniform(-2.31,2.31), s.rng.uniform(-2.31,2.31)
            w = s.rng.uniform(1,2.11)
            b(dx+sx,dy+2.01-.209*(sx*sx+sz*sz)+s.rng.uniform(-.88,.79),dz+sz,
              w,s.rng.uniform(1.13,2.29),w,s.rng.choice(['ff9fca','f675ac','ffc0d8','ed669e','ffb1d6']),LEAF)
        for k in range(5):
            b(dx+s.rng.uniform(-1.88,1.88),dy-.61,dz+s.rng.uniform(1.45,2.22),
              .66,s.rng.uniform(1.2,2.1),.59,'d9558c',LEAF)
    s.matrix = root


def hanging(s,x,y,z,l,near=False):
    for j in range(l):
        shade = s.rng.choice(['255529','518621','478422','77ab26','6c9e24'])
        kind = GRASS if near else LEAF
        s.box(x,y-j*.636,z,.183,.81,.21,shade,kind)
        if j==0 or s.rng.random()<.66:
            s.box(x+.186*(-1)**j,y-j*.636,z+.065,.464,.35,.302,shade,kind)


def wildflowers(s,x,y,z,size,near=False):
    b = s.box
    k = GRASS if near else LEAF
    for i in range(4):
        b(x+s.rng.uniform(-.31,.31)*size,y+.234*size,z+s.rng.uniform(-.21,.21)*size,
          size*.102,size*s.rng.uniform(.36,1.05),size*.105,
          s.rng.choice(['70a820','b1dc2a','428032','497d1f']),k)
    b(x,y+.34*size,z,.08*size,.84*size,.08*size,'33942d',k)
    color = s.rng.choice(['ff5a9b','fff2e1','ffce36','bb6aff','ff9ece'])
    for dx,dy in ((0,.17),(.17,0),(-.17,0),(0,-.17)):
        b(x+dx*size,y+(.792+dy)*size,z,.201*size,.201*size,.15*size,color,k)
    b(x,y+.792*size,z+.09*size,.167*size,.168*size,.092*size,'ffd637',k)


def shelf(s):
    s.group('Floating garden - basalt and limestone')
    b = s.box
    # The north face is terraced. Three carved channels exit over different ledges.
    for i in range(-23,24):
        span = int(15*sqrt(max(.01,1-(i/24)**2)))+s.rng.randint(-1,1)
        for j in range(-span,span+1):
            r = sqrt((i/24)**2+(j/16)**2)
            drop = 2.45+22.5*max(0,1-r)**1.11 + s.rng.uniform(-.89,2.36)
            top = 0 if r<.75 else s.rng.choice([-.44,-.16,.11,.41])
            channel = (abs(i+15)<1.9 or abs(i+6)<2 or abs(i-15)<2) and j>6
            if channel:
                top = -.62
            root = s.rng.choice(['4a5777','596381','436384','6a7192','334973'])
            b(i,(top-drop)/2-.62,j,1.014,drop+top-.72,1.025,root)
            b(i,top-.706,j,1.019,.992,1.023,s.rng.choice(['976c48','7a5837','835332']))
            b(i,top-.09,j,1.043,.39,1.042,s.rng.choice(['81af2d','94bd28','6b9615','97ce38','459422']))
            if not channel and r>.82 and s.rng.random()<.29:
                wildflowers(s,i,top,j,s.rng.uniform(.61,1.42))
            if j==span and not channel:
                if s.rng.random()<.69:
                    hanging(s,i,top-.02,j+.62,s.rng.randint(3,14))
                if s.rng.random()<.31:
                    b(i,top-.63,j+.45,1.2,1.33,1.33,'589935',LEAF)
            if r>.58 and s.rng.random()<.28:
                b(i,-drop+.1,j,1,2.5,.992,s.rng.choice(['304e6c','34708c','2f4e79']))
    for x,z,d in [(-6,4,9),(-10,6,6),(-11,3,7),(2,6,9),(3,7,5),(11,3,4),(14,4,5)]:
        b(x,-15+abs(x)*.63,z,1.56,d+6,1.76,'159cd0')
        b(x,-18+abs(x)*.63-d*.5,z,.9,1.26,1.35,'39ade3')
    s.group('Temple garden - flowering cherries and cypresses')
    sakura(s,17.35,0,2.82,1.34)
    sakura(s,-18,.16,-2.7,.73)
    for x,z,h in [(-20,4.5,6.2),(-13.5,4,9.76),(-8.98,7.99,6.2),(9.08,7.53,7.7),
                  (13.81,5.1,10.43),(-12,-10.7,12.5),(19,-4.41,6.55),(-17,5.4,4.32),
                  (-2.4,-12,16),(5.4,-11,11.67)]:
        cypress(s,x,z,h)
    for x,z,w,h,reach in [(-15,12.2,2.32,26.5,4.37),(-6,15.92,2.86,28.3,3.38),(15,13,2.39,26.4,4.01)]:
        s.waterfall(x,.139,z,w,h,reach,run=z-6.46)


def foreground(s):
    s.group('Ridge - flowering meadow')
    b = s.box
    stone = ['373451','384870','4f5362','585769','3e4659']
    turf = ['498022','316021','77a518','6d8d1e','9cbc26','4e7522']
    trail = ['c57e4f','e6ae6e','bd8b54','c7996b','9e7042']
    for i in range(-5,66):
        left = max(0,20-i)
        right = max(0,i-48)
        back = int(3.2*sin(i*.36)+s.rng.uniform(-1,1))
        for j in range(back,15):
            stone_path = abs(i - (20+max(0,j-3)*1.3+1.6*cos(j*.57)))< 1.65+j*.17
            if j>back+4 and i not in range(10,44) and s.rng.random()<.14:
                continue
            top = 3.18-j*.198+left*.35+right*.139
            if not stone_path:
                top += (s.rng.choice([.2,.41,.62,1.40]) if left>4 or right>6 else s.rng.choice([0,.31,.52]))
            if i<9 and j<6:
                top += s.rng.uniform(-.35,1.6)+max(0,5-i)*.75
            b(i,top-5,j,1.03,9.97,1.03,s.rng.choice(stone),NEAR)
            if stone_path:
                b(i,top-.12,j,1,.391,1.01,s.rng.choice(trail if s.rng.random()>.39 else stone),NEAR)
                continue
            b(i,top-.26,j,1.09,.61,1.08,s.rng.choice(turf),NEAR)
            if s.rng.random()<.157:
                wildflowers(s,i,top+.07,j,s.rng.uniform(.71,1.91),True)
            if s.rng.random()<.45:
                for n in range(3):
                    b(i+s.rng.uniform(-.42,.42),top+.124,j+s.rng.uniform(-.37,.37),
                      .079,s.rng.uniform(.23,.75),.19,s.rng.choice(turf),GRASS)
            if j==back and s.rng.random()<.19:
                b(i,top+.37,j,1.04,1.14,1.06,s.rng.choice(stone),NEAR)
                b(i,top+.92,j,1.06,.39,1.11,s.rng.choice(turf),NEAR)
    s.group('Ridge - sheltering rock and lianas')
    s.matrix = at(0,0,500) @ rx(.12) @ ry(-.19) @ Matrix.Scale(28,4)
    for i in range(-5,19):
        for j in range(4):
            underside = min(34,24+max(0,i)*.595)+s.rng.uniform(-1.12,1.45)
            b(i,underside+5,j,1.035,10,1.065,s.rng.choice(stone),NEAR)
            if j==3:
                b(i,underside+.82,j+.47,1.02,1.83,1.16,s.rng.choice(turf),GRASS)
                if i in (0,2,6,9,10,12,16,17):
                    hanging(s,i,underside+.28,j+1.01,s.rng.randint(3,14),True)
    for i in range(-3,6):
        b(i,23.1+i*.82,1,1.12,12,2.1,s.rng.choice(stone),NEAR)
        b(i,27.54+i*.49,2.46,1.12,9.48,2.25,s.rng.choice(stone),NEAR)
    for x,z,h in [(0,1.3,25),(1,1.5,23),(2,1.21,21.5),(3,1.08,17.1)]:
        b(x,h/2,z,1.05,h,1.23,s.rng.choice(stone),NEAR)
        b(x,h+.16,z,1.06,.47,1.33,s.rng.choice(turf),NEAR)


def construct(s):
    s.matrix = at(1214,546,0) @ rx(.20) @ ry(-.32) @ Matrix.Scale(14.55,4)
    shelf(s)
    temple(s)
    s.matrix = at(0,0,500) @ rx(.175) @ Matrix.Scale(28,4)
    foreground(s)
    from wildlife import gardens
    gardens(s)
