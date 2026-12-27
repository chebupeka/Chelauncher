"""Waterline meshes. Trace the shore in the camera plate, with cut-outs for rocks,
piers and lilies. X runs right, image Y runs down. The distance coordinate controls depth.
"""
from mathutils import Matrix

LAKE = 14


def curve(line,x):
    if x <= line[0][0]:
        return line[0][1]
    for (x0,y0),(x1,y1) in zip(line,line[1:]):
        if x <= x1:
            return y0+(y1-y0)*(x-x0)/max(.001,x1-x0)
    return line[-1][1]


def intersections(x,poly):
    levels = []
    for (x0,y0),(x1,y1) in zip(poly,poly[1:]+poly[:1]):
        if min(x0,x1)<=x<max(x0,x1):
            levels.append(y0+(y1-y0)*(x-x0)/(x1-x0))
    levels.sort()
    return list(zip(levels[::2],levels[1::2]))


def lake(stage, shore, bank, holes=(), reflection=None, color='164960', depth=260, pitch=2.1, step=5):
    stage.group("Water - lake")
    stage.matrix = Matrix.Identity(4)
    left,right = int(shore[0][0]),int(shore[-1][0])
    top,bottom = int(min(pt[1] for pt in shore)),int(max(pt[1] for pt in bank))
    columns = {}
    for x in range(left,right+step,step):
        far,near = curve(shore,x),curve(bank,x)
        axis = curve(reflection or shore,x)
        masks = [interval for hole in holes for interval in intersections(x,hole)]
        for y in range(top,bottom+3,3):
            clearance = min(near-y,y-far)
            for a,b in masks:
                clearance = min(clearance,max(a-y,y-b))
            alpha = max(0,min(1,clearance/7.6))
            columns[(x,y)] = ((x,941-y,depth+pitch*(y-axis)),(axis,alpha))
    # Discard fully occluded cells. Blend the last few pixels against the illustrated banks.
    for x in range(left,right,step):
        for y in range(top,bottom,3):
            row = [columns[k] for k in ((x,y),(x,y+3),(x+step,y+3),(x+step,y))]
            if any(uv[1]>.005 for p,uv in row):
                points,uvs=zip(*row)
                stage.quad(points,color,LAKE,uvs)


def construct(stage):
    if stage.name=='gears':
        import mill
        mill.construct(stage)
    elif stage.name=='arcanum':
        import arcanum
        arcanum.construct(stage)
    elif stage.name=='twilight':
        import twilight
        twilight.construct(stage)
    elif stage.name=='farm':
        import farm
        farm.construct(stage)
    elif stage.name=='wasteland':
        import wasteland
        wasteland.construct(stage)
    elif stage.name=='dungeon':
        import dungeon
        dungeon.construct(stage)
    elif stage.name=='reactor':
        import reactor
        reactor.construct(stage)
    elif stage.name=='orbit':
        import orbit
        orbit.construct(stage)
    else:
        raise ValueError('Unknown stage '+stage.name)
