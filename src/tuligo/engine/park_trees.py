"""Branching, light-permeable broadleaf crowns for the park study."""
import math

import numpy as np

from . import arch_mesh as mesh


# Warm light-green to deep olive, shared with the plan symbols.
PALETTE = ((88,112,56),(105,126,64),(121,139,73),(135,149,74),(158,168,83),
           (173,181,93),(104,129,78),(136,154,80),(95,118,54),(183,184,100))


def leaf_materials():
    for i, rgb in enumerate(PALETTE):
        base = (np.array(rgb)/255)**2.2
        for j, factor in enumerate((.79,1.08,1.45)):
            mesh.paint(f"Foliage_{i}_{j}", np.minimum(1,base*factor).tolist(), .95)


def _unit(a):
    return a / np.linalg.norm(a,axis=-1,keepdims=True)


def _wood(start, end, r0, r1, sides=6):
    """Capped tapered branch segments, batched by level. Joints overlap at the forks."""
    axis = _unit(end-start)
    other = np.where(abs(axis[:,2:]) > .94, [0,1,0], [0,0,1])
    u = _unit(np.cross(other,axis))
    v = np.cross(axis,u)
    t = np.arange(sides)[:,None]*(math.tau/sides)
    circle = u[:,None,:]*np.cos(t)+v[:,None,:]*np.sin(t)
    a = start[:,None,:] + circle*np.asarray(r0).reshape(-1,1,1)
    b = end[:,None,:] + circle*np.asarray(r1).reshape(-1,1,1)
    c,d = np.roll(a,-1,axis=1),np.roll(b,-1,axis=1)
    mesh.add("Trunk",np.stack([a,c,d,a,d,b],axis=2))
    for ring,order in ((a,[0,2,1]),(b,[0,1,2])):
        faces = [[0,j,j+1] for j in range(1,sides-1)]
        mesh.add("Trunk",ring[:,np.array(faces)[:,order]])


def _sprays(forks, tips, rad, tone, rng, n=17, min_pitch=-.61):
    """Folded leaf sprays rooted along each twig. The open spaces also break up the shadow."""
    size = len(tips)*n
    t = (np.tile(np.arange(n),len(tips))+rng.uniform(.05,.95,size))/n
    t = t[:,None]
    root = forks.repeat(n,axis=0)+(tips-forks).repeat(n,axis=0)*t
    az = np.arange(size)[:,None]*2.399963 + rng.uniform(-.42,.42,(size,1))
    inclination = rng.uniform(min_pitch,.77,(size,1))+.25*t
    flat = np.column_stack([np.cos(az),np.sin(az),np.zeros(size)])
    direction = flat*np.cos(inclination)+[0,0,1]*np.sin(inclination)
    across = np.column_stack([-np.sin(az),np.cos(az),np.zeros(size)])
    across = _unit(across+np.cross(direction,across)*rng.uniform(-.72,.72,(size,1)))
    normal = np.cross(direction,across)
    length = rad*rng.uniform(.155,.26,(size,1))
    span = length*rng.uniform(.22,.34,(size,1))*across
    axis, ridge = length*direction, length*normal
    mid = root+axis*.47
    vertices = np.stack([root, root+.27*axis-.87*span, root+.64*axis-span,
                         root+axis-.029*ridge, root+.64*axis+span, root+.27*axis+.87*span,
                         mid+ridge*.083, mid-ridge*.041],axis=1)
    faces = [[i,(i+1)%6,6] for i in range(6)]+[[(i+1)%6,i,7] for i in range(6)]
    pigment = t[:,0]*.45+inclination[:,0]*.13+rng.uniform(0,.76,size)
    shades = np.digitize(pigment,[.42,.87])
    for j in range(3):
        mesh.add(f"Foliage_{tone}_{j}",vertices[shades==j][:,faces])


def shrub(index, center, radius, height, tone, rng, description):
    """Low, multi-stemmed thicket with folded foliage along spreading shoots."""
    mesh.local(0,*center,0)
    mesh.group(f"Shrub_{index:03d}","RiparianShrub",description)
    count = 11
    angle = np.arange(count)*2.399963+rng.uniform(0,math.tau)
    reach = np.linspace(.12,.93,count)*rng.uniform(.8,1.08,count)
    offsets = np.column_stack((np.cos(angle),np.sin(angle)))*reach[:,None]*radius
    roots = np.column_stack((.14*offsets,np.zeros(count)))
    tops = height*(1-.35*reach**2)*rng.uniform(.78,1.,count)
    tips = np.column_stack((offsets,tops))
    forks = tips * [.38,.38,.63]
    _wood(roots,forks,.021,.015,5)
    _wood(forks,tips,.016,.005,4)
    _sprays(forks,tips,radius*1.87,f"bank_{tone}",rng,n=8,min_pitch=-.18)
    # Branch off near the foot to fill the gaps below the upper shoots.
    low = forks[::2]*.40
    ends = tips[::2]*[.93,.93,.47]
    _wood(low,ends,.011,.004,4)
    _sprays(low,ends,radius*1.37,f"bank_{tone}",rng,n=6,min_pitch=.02)


def tree(index, center, radius, rng, description):
    mesh.local(0,*center,0)
    mesh.group(f"Tree_{index:03d}","ProposedTree",description)
    trunk = min(.22,.055*radius)
    clear = min(2.3,.76*radius)
    rise = radius*rng.uniform(1.18,1.72)
    lean = rng.uniform(-.105,.105,2)*radius
    phase = rng.uniform(0,math.tau)
    # Keep the first section vertical so the planting point remains the base centre.
    levels = np.array([0.,clear*.63,clear,clear+.23*rise,clear+.43*rise,clear+.67*rise])
    stem = np.column_stack((np.linspace(0,1,6)[:,None]**2*lean,levels))
    stem[1,:2] = 0
    widths = trunk*np.array([1.23,.92,.79,.60,.43,.25])
    _wood(stem[:-1],stem[1:],widths[:-1],widths[1:]*1.03,10)

    # Stagger scaffold branches around the leader. Lower whorls spread further.
    count = int(rng.integers(12,16))
    tier = np.linspace(.02,1,count)
    angle = phase+np.arange(count)*2.399963+rng.uniform(-.23,.23,count)
    reach = (.75-.61*tier**rng.uniform(3.7,5.4))*rng.uniform(.87,1.12,count)
    radial = np.column_stack((np.cos(angle),np.sin(angle)))
    forks = np.column_stack((radial*reach[:,None]*radius+tier[:,None]*lean,
                             clear+rise*(tier*.71+.13+rng.uniform(-.09,.09,count))))
    z = clear*.79+tier*(rise*.46+clear*.21)
    start = np.column_stack([np.interp(z,levels,column) for column in stem.T])
    elbow = start+.45*(forks-start)
    elbow[:,:2] += rng.uniform(-.055,.055,(count,2))*radius
    elbow[:,2] -= .03*rise
    _wood(start,elbow,trunk*.49,trunk*.31)
    _wood(elbow,forks,trunk*.33,trunk*.15)

    shoots = 6
    az = np.tile(np.arange(shoots),count)*math.tau/shoots+np.repeat(angle,shoots)
    az += rng.uniform(-.31,.31,len(az))
    extent = rng.uniform(.14,.28,len(az))
    offsets = np.column_stack((np.cos(az)*extent,np.sin(az)*extent,rng.uniform(-.115,.27,len(az))))
    origins = np.repeat(forks,shoots,axis=0)
    origins += (elbow-forks).repeat(shoots,axis=0)*rng.uniform(0,.44,(len(az),1))
    tips = origins + radius*offsets
    # Constrain spread to the plan's nominal crown size, leaving room for terminal sprays.
    tips[:,:2] /= np.maximum(1,np.linalg.norm(tips[:,:2],axis=1,keepdims=True)/(.92*radius))
    _wood(origins,tips,trunk*.155,trunk*.045,4)
    _sprays(origins,tips,radius,int(rng.integers(len(PALETTE))),rng)
