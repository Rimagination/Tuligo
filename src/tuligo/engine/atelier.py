"""Design-led, reusable product families. Dimensions are in metres, Z upwards."""
from .authoring import positive


def paint(finish,color,roughness,variation,relief,cells,seed,px=512):
    return dict(finish=finish,color=color,roughness=roughness,variation=variation,
                relief=relief,cells=cells,size=[px,px],seed=seed)


def planter(diameter,height,wall,drain):
    """Rolled lip, undercut foot, fluted greenware, unglazed stoneware base."""
    sx=diameter/.240
    sz=height/.205
    if not .025<wall/diameter<.055 or not .035<drain/diameter<.23:
        raise ValueError('Use a wall 2.5..5.5% and a drain 3.5..23% of diameter')
    w=wall*1000/sx
    b=drain*500/sx
    def turn(stations,material,**kw):
        return dict(type='turned',material=material,center_m=[0,0,0],
                    profile_m=[[x*sx/1000,z*sz/1000,f*sx/1000] for x,z,f in stations],**kw)

    # Smooth hand-thrown section. Independently controllable ribs fade at both ends.
    outside=[(82,16,0),(85,16.1,0),(87,16.9,0),(88.6,18.4,0),(89,20,0),
             (89,21,0),(88.6,22,0),(88.4,23,0),(89,24.2,0),(90.4,25.6,.1),
             (92,27,.4),(93.5,29,.9),(95,31,1.5),(96.6,34,2.1),
             (100,40,2.75),(104.8,50,3.25),(109,60,3.4),(112.7,70,3.5),
             (115.7,81,3.6),(117.9,93,3.6),(119.3,105,3.6),(120,117,3.6),
             (120,129,3.6),(119.4,140,3.6),(118,150,3.5),(116,159,3.4),
             (113.6,167,3.2),(111.9,172,2.8),(111,175,2.1),(110.5,177,1.4),
             (110,179,.7),(109.8,181,.25),(109.6,183,0),(109.8,185,0)]
    rim=[(110.4,187,0),(111.8,188.4,0),(114.1,189.7,0),(116.1,191.3,0),
         (117.4,193.4,0),(118,196,0),(117.9,198.1,0),(117.4,200.2,0),
         (116.2,202.3,0),(114,204.1,0),(111.7,205,0),(109.6,204.95,0),
         (107.8,204.2,0),(106.3,202.5,0),(105.7,200.5,0),(105,197,0)]
    interior=[(110-w,189,0),(109-w,184,0),(110-w,178,0),(114-w,164,0),
              (117-w,150,0),(119-w,133,0),(119-w,114,0),(118-w,100,0),
              (115-w,84,0),(110-w,66,0),(100-w,45,0),(96-w,37,0),
              (92-w,31,0),(87-w,27.7,0),(80-w,25,0),(70-w,24,0),
              (b+4,22,0),(b+1,21.5,0),(b,20.5,0),(b,16,0)]
    foot=[(b+.7,6,0),(66,6,0),(70,5.8,0),(72,4,0),(72.5,1,0),(73.4,0,0),(78.8,0,0),
          (80.4,.5,0),(81.4,2,0),(81.6,4,0),(81.9,11,0),(82.8,13,0),
          (84.2,14,0),(84.4,15.5,0),(84.2,16,0),(b,16,0),(b,7,0)]
    return dict(parts={
        'Porcelain':turn(outside+rim+interior,'Lagoon',resolution=576,flutes=48,throw_m=.00021*sx),
        'Footring':turn(foot,'Biscuit',resolution=256)},
        materials={'Lagoon':paint('glaze',[.13,.426,.406],.158,.43,.00017,29,124,2048),
                   'Biscuit':paint('stoneware',[.65,.482,.367],.75,.56,.0016,17,28)})


def sofa(width,depth,height):
    """Build both upholstery and the exposed wood structure, including the rear."""
    if not 1.55<width/depth<2.85 or not .68<height/depth<1.16:
        raise ValueError('These proportions call for a new sofa design')
    sx,sy,sz=width/1920,depth/910,height/865
    unit=min(sx,sy,sz)
    materials={
        'Saffron':paint('linen',[.672,.441,.314],.83,.224,.00041,43,14,768),
        'Cording':paint('linen',[.572,.335,.211],.79,.18,.00048,7,31,128),
        'Flax':paint('linen',[.936,.718,.506],.79,.19,.00035,8,16,128),
        'OatCord':paint('linen',[.81,.716,.548],.81,.16,.00038,7,25,128),
        'Walnut':paint('walnut',[.392,.241,.151],.33,.36,.00019,18,29,768),
        'Legwood':paint('walnut_axial',[.389,.234,.142],.37,.38,.00013,18,51),
        'Juniper':paint('linen',[.139,.328,.288],.90,.37,.00053,39,27,768),
        'Oat':paint('stripe',[.909,.813,.644],.87,.20,.00043,41,7,768)}
    parts={}
    def pad(key,loc,size,corner,roll,crown,fold,phase,mat='Saffron',tilt=(0,0,0),
            trim=False,stitches=0,tile=.198,axes=None):
        scale=axes or (sx,sy,sz)
        part=dict(type='upholstery',material=mat,size_m=[a*b for a,b in zip(size,scale)],
                  center_m=[a*b for a,b in zip(loc,(sx,sy,sz))],corner_m=corner*unit,
                  roll_m=roll*unit,crown_m=crown*unit,fold_m=fold*unit,phase=phase,
                  tilt_deg=list(tilt),tile_m=tile,resolution=66 if mat!='Walnut' else 90)
        parts[key]=part
        if trim:
            edging={'Saffron':'Cording','Oat':'OatCord'}.get(mat,mat)
            parts[key+'Welt']=dict(part,type='welt',thread_m=3.1*unit,material=edging,resolution=104)
        if stitches:
            parts[key+'Thread']=dict(part,type='stitch',material='Flax',thread_m=.52*unit,stitches=stitches)

    pad('Plinth',(0,0,173.5),(1790,832,59),73,9,0,0,0,mat='Walnut',tile=.657)
    pad('Deck',(0,0,246),(1500,854,91),71,18,4,.5,2.5)
    pad('Rear',(0,405,500),(1464,580,100),54,29,10,1.,3.5,tilt=(-90,0,0),
        axes=(sx,sz,sy))
    for side,label in [(-1,'Left'),(1,'Right')]:
        for end,face in [(-1,'Front'),(1,'Rear')]:
            base=(842*side*sx,351*end*sy)
            profile=[(15,0),(20,0),(21,1),(21.6,4),(22,12),(27,82),(31,136),
                     (31,146),(30,148),(5,148),(.1,148),(.1,0)]
            parts[label+face+'Leg']=dict(type='turned',material='Legwood',
                center_m=[base[0],base[1],0],lean_m=[-25*side*sx,-25*end*sy,0],resolution=64,
                profile_m=[[r*unit,z*sz*153/148,0] for r,z in profile])
        pad(label+'Arm',(846*side,-3,437.5),(475,904,228),106,74,28,3.6,1.7*side,
            tilt=(0,90*side,0),axes=(sz,sy,sx),trim=True,stitches=305)
        pad(label+'Seat',(366*side,-103,375),(728,695,199),83,58,19,3.4,2.2+side,
            trim=True,stitches=340)
        parts[label+'Seat']['press_m']=[side*116*sx,98*sy,10*sz]
        pad(label+'Back',(365*side,264,655),(723,417,220),89,58,30,4.4,4.9+side,
            tilt=(81,0,0),axes=(sx,sz,sy),trim=True,stitches=292)
    pad('ForestPillow',(-500,59,638),(353,356,199),65,37,42,5.5,1.3,mat='Juniper',
        tilt=(75,-6,6),trim=True,tile=.155,axes=(sx,sz,sy))
    pad('StripePillow',(464,81,597),(425,276,136),52,30,34,5,3.7,mat='Oat',
        tilt=(73,6,-10),trim=True,tile=.127,axes=(sx,sz,sy))
    return dict(parts=parts,materials=materials)


def collection(kind,params):
    expected={'planter':{'diameter','height','wall','drain'},'sofa':{'width','depth','height'}}
    if kind not in expected or set(params)!=expected[kind] or not all(map(positive,params.values())):
        raise ValueError('Expected the dimensions of the selected product family')
    return (planter if kind=='planter' else sofa)(**params)


def lighting(subject, materials):
    """Feathered key, fill, edge and reflection cards for a warm seamless still."""
    ceramic=subject=='planter'
    def lamp(az,el,w,h,rgb):
        return dict(azimuth_deg=az,elevation_deg=el,size_deg=[w,h],radiance=rgb)
    return dict(pbr={name:{'asset':'glb:uv0'} for name in materials},
                studio_set=dict(floor_rgb=[.51,.45,.386],roughness=.86),
                exposure=.54 if ceramic else .57,fill=.18,contrast=1.04,saturation=1.02,
                bloom=.012,haze=0.,grain=0.,ray_scale=40 if ceramic else 8,
                softboxes=[lamp(-150,40,36,45,[12.9,11.7,10.2]),
                           lamp(-42,26,38,35,[2.38,2.5,2.75]),
                           lamp(100,56,37,21,[8.8,9.1,9.6]),
                           lamp(-112,14,8,47,[3.9,3.68,3.4])])
