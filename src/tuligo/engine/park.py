"""Scanned botanical assets and measured sky. Restricted to an existing colonnade garden."""
from random import Random
import math


def colonies(q, intensity):
    rng = Random(19460202)
    plants = {}
    apron = max(3.76,q['width']*.19)
    w = (q['width'] + 2*q['plinth_step']*(q['steps']-1))
    x = w/2 + apron
    y = q['length']/2 + q['plinth_step']*(q['steps']-1) + apron
    path = (q['approach_width'] if q['approach'] else min(w*.37,10))/2
    if x-path<5.2:
        raise ValueError('Check the garden strips before binding the measured-park profile')

    def group(kind,a,b,rx,ry,count,l,h):
        for _ in range(count):
            angle = rng.uniform(0,math.tau)
            radius = math.sqrt(rng.random())
            px = a + math.cos(angle)*rx*radius
            py = b + math.sin(angle)*ry*radius
            if abs(px)<x+.17 and (abs(py)<y+.13 or abs(px)<path+.18):
                continue
            height = rng.uniform(l,h)
            row = [px,py,-.006-height*.026,height,rng.uniform(0,math.tau),rng.randrange(120),rng.uniform(.83,1.17)]
            plants.setdefault(kind,[]).append([round(v,5) for v in row])

    for sign in [-1,1]:
        # Irregular groups rather than a regular mirrored line of bushes.
        for j in range(11):
            a = sign*rng.uniform(path+.72,x-1.02)
            b = -y-rng.uniform(.43,4.38)
            group('periwinkle_plant',a,b,.53,.56,5,.14,.36)
            group('flower_gazania',a+.2,b-.34,.49,.31,3,.115,.245)
        for j in range(8):
            a=sign*rng.uniform(path+.46,x-1.41)
            b=-y-rng.uniform(.58,2.34)
            group('shrub_02',a,b,.74,.48,6,.19,.44)
            group('fern_02',a-sign*.27,b-.45,.67,.5,4,.17,.43)
        for j in range(8):
            b=rng.uniform(-y+1,y-3)
            group('shrub_01',sign*(x+2.61),b,1.02,2.04,4,.42,.94)
            group('fern_02',sign*(x+.91),b,1.03,2.32,10,.29,.64)
            group('periwinkle_plant',sign*(x+.58),b,1.07,2.47,9,.24,.52)
        for j in range(24):
            b=rng.uniform(-y-6,y+6)
            group('shrub_04',sign*(x+rng.uniform(5.32,9.23)),b,2.14,3,5,.48,1.09)
            group('shrub_01',sign*(x+6.38),b,2.03,2.72,3,1.08,1.91)
        group('grass_medium_02',sign*(x+path)*.5,-y-5.1,(x-path)*.62,5.73,330+intensity*60,.042,.102)
        group('grass_medium_02',sign*(x+3.05),0,3.26,y+8,640,.047,.116)
    for _ in range(22):
        group('shrub_04',rng.uniform(-29,29),y+rng.uniform(3,9),2.81,1.3,6,.58,1.22)
    return plants


def apply(art, context, shot, q, state):
    light=state['light']
    shot.update(azimuth_deg=[-54.,-42.6,-36.,-29.,-31.5][light],elevation_deg=47.900390625)
    art.update(field_env="kloofendal_48d_partly_cloudy_puresky",field_sky=[1.48,1.4,1.22,1.38,1.33][light],field_sun=[1.,1.1,1.19,1.21,1.26][light],sky_radiance=.795,exposure=.901,
               saturation=1.036,contrast=1.04,shoulder=.85,glare=.096,bloom=.093,
               optics=.73,grove=.485,leaf=.64,botany_gain=.863)
    art['specimens']=colonies(q,state['plant'])
    pbr=art['pbr']
    for k in ['Marble','Ashlar','Limestone']:
        pbr[k].update(asset='mat.field.white_plaster_02@1',finish='mineral',
                      tile_m=q['height']*1.09,grade_m=q['deck'],weather=.56+.185*state['material'],
                      normal_scale=.42,roughness_mul=.984)
    pbr['Granite'].update(asset='mat.field.marble_01@1',tile_m=2.66,finish='raw',normal_scale=.45,
                          tint=[1.01,1.26,1.86],variation=.86)
    pbr['Plaza'].update(asset='mat.field.precast_stone_paving@1',tile_m=3.09,finish='raw',
                        normal_scale=.18+.063*state['paving'],roughness_mul=.98,tint=[.93,1.095,1.526],variation=.86)
    art['materials']['turf']['color']=[.226,.377,.12]
    context['shrubs']={}
    apron=max(3.76,q['width']*.19)
    x=q['width']*.5+q['plinth_step']*(q['steps']-1)+apron
    y=q['length']*.5+q['plinth_step']*(q['steps']-1)+apron
    context['trees'].extend([[x+9.61,-y-6.15,-.09,1,9.51,10.73,22.45,163],
                             [x+8.36,-y-2.31,-.06,0,9.45,10.42,18.18,127]])
    context['planting']['density']=1.31
    # Reduce the uniform background rows without removing their canopy shadows.
    for t in context['trees']:
        if t[1]>18 or abs(t[0])>21:
            t[4]*=.88
            t[6]*=.87

