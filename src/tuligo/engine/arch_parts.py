"""Reusable parametric details in metres. X right, local facade faces -Y. Origins at bases."""
import numpy as np
from math import pi, sin, cos, sqrt, acos
from tuligo.engine import arch_mesh as g
from tuligo.engine.arch_mesh import (box,beam,prism,revolve,arc,disc,ball,strip,cylinder,
                       ivory,cap,recess,pave,trim,bronze,gold,glass,iron,dark,copper,terra,tile)
joint=g.paint('Mortar',[.278,.244,.188])
stone=g.paint('Ashlar',[.699,.626,.512])
accent=g.paint('Relief',[.631,.54,.418])
def column(name,x,y,z,height,diameter,order='doric',flutes=20,source='layout'):
    if order not in ('doric','ionic','plain') or height<diameter*2 or flutes<0:raise ValueError('Column proportions')
    r=diameter/2
    g.group(name,'Column',source,'derived')
    foot=order=='ionic'
    def lathe(p):revolve(ivory,x,y,[(r*u,z+v*r) for u,v in p],64)
    if foot:
        box(cap,x,y,z+.087*r,2.35*r,2.35*r,.174*r)
        lathe([(0,.17),(1.14,.17),(1.19,.21),(1.18,.28),(1.05,.34),(1.025,.43),(1.1,.48),(1.13,.55),(1,.65),(0,.65)])
    a=z+(.63*r if foot else 0)
    b=z+height-.862*r
    n=max(64,flutes*6) if not flutes else flutes*max(6,2*int(np.ceil(32/flutes)))
    profile=[(r*(1-.15*(q**1.43)),a+(b-a)*q) for q in np.linspace(0,1,9)]
    revolve(ivory,x,y,profile,n,.031*r if flutes else 0,channels=flutes)
    # Separate drum joints are recessed into the high points of the fluting.
    for q in np.linspace(.095,.91,9):
        h=a+(b-a)*q;u=r*(1-.15*q**1.43)
        revolve(recess,x,y,[(u+.001,h-.0028),(u+.001,h+.0028)],n,.031*r if flutes else 0,channels=flutes)
    top=z+height
    revolve(ivory,x,y,[(r*u,top-r*v) for u,v in [(0,.87),(.86,.87),(.88,.846),(.866,.771),(.89,.738),(.89,.68),(.875,.623),(1.025,.495),(1.098,.342),(1.107,.286),(0,.286)]],72)
    for f in [.637,.715,.799]:cylinder(cap,x,y,top-r*f,top-r*(f-.025),.907*r,48)
    box(ivory,x,y,top-.16*r,r*2.37,r*2.37,.32*r)
    if foot:
        for sign in [-1,1]:
            xx=x+sign*.979*r
            disc(ivory,xx,y,top-.551*r,.413*r,2.02*r)
            for facing in (-1,1):
                disc(recess,xx,y+facing*1.024*r,top-.551*r,.326*r,.033*r)
                theta=np.linspace(0,pi*3.84,37)
                t=np.linspace(.359,.027,len(theta))*r
                points=list(zip(xx+sign*t*np.cos(theta),y+facing*1.056*r+theta*0,top-.551*r+t*np.sin(theta)))
                for p,q in zip(points,points[1:]):beam(ivory,p,q,.064*r)

def dome(name,x,y,base,radius,rise,panels=64):
    if not 0<rise<=radius or panels<8:raise ValueError('Use a spherical cap up to a hemisphere')
    g.group(name,'Dome','Spherical cap fitted to base and crown','derived')
    R=(rise**2+radius**2)/(2*rise)
    theta=np.linspace(acos(1-rise/R),0,41)[:,None]
    def skin(a,b,delta,n):
        u=np.linspace(a,b,n+1)[None,:]
        d=(R+delta)*np.sin(theta)
        return np.stack([x+d*np.cos(u),y+d*np.sin(u),base+rise-R+(R+delta)*np.cos(theta)+u*0],axis=-1)
    for j in range(panels):
        a=2*pi*j/panels
        strip('Patina'+str((j*13+j//3)%5+1),skin(a,2*pi*(j+1)/panels,0,4))
        u=skin(a-.002,a+.002,radius*.004,1)
        v=skin(a-.002,a+.002,0,1)
        limit=base+rise
        u[:,:,2]=np.minimum(u[:,:,2],limit)
        strip(copper,np.stack([v[:,0],u[:,0],u[:,1],v[:,1]],axis=1)[:-3])
    for h in np.linspace(float(theta[0,0])*.164,float(theta[0,0]),9):
        revolve(copper,x,y,[((R+.006)*sin(t),min(base+rise,base+rise-R+(R+.006)*cos(t))) for t in (h+.001,h-.001)],panels*4)

def portal(name,x,y,z,w,h,arched=True,open_bay=False):
    if min(w,h)<=0 or (arched and h<w):raise ValueError('Invalid opening')
    g.group(name,'Opening','Facade schedule / estimated trim','assumed')
    r=w/2;u=w*.049
    head=z+h-(r if arched else 0)
    for s in [-1,1]:
        box(ivory,x+s*(r+u),y,(head+z)/2,2*u,u*3,head-z)
        box(accent,x+s*(r+2.24*u),y,(head+z)/2,.53*u,2.2*u,head-z)
        box(cap,x+s*(r+u),y,head-.46*u,u*3,u*4,u)
    if open_bay:
        box(dark,x,y,(head+z)/2,w,.084,head-z)
    if not open_bay:
        box(dark,x,y,(head+z)/2,w,.081,head-z)
        for s in [-1,1]:
            for j in range(5):
                hh=(head-z)/5
                for i in range(2):
                    xx=x+s*(i+.5)*w/4
                    zz=z+(j+.5)*hh
                    box(bronze,xx,y-.064,zz,w*.234,.055,hh*.963)
                    box(gold,xx,y-.11,zz,w*.199,.041,hh*.8)
                    box(bronze,xx,y-.14,zz,w*.175,.045,hh*.727)
                    disc(gold,xx,y-.172,zz,w*.024,.043,12)
            box(gold,x+s*w*.033,y-.198,z+.427*(head-z),w*.014,.134,.116*h)
    if arched:
        for j in range(21):
            a,b=pi*j/21,pi*(j+1)/21
            if not open_bay:prism(glass,[(x,head),(x+r*cos(a),head+r*sin(a)),(x+r*cos(b),head+r*sin(b))],y-.035,y+.024)
            arc(ivory,x,y,head,r,r+u*2,u*3.29,2,a+.002,b-.002)
        arc(cap,x,y,head,r+2*u,r+2.56*u,3.9*u)
        if not open_bay:
            for a in np.linspace(0,pi,13):beam(iron,(x,y-.058,head),(x+r*cos(a),y-.058,head+r*sin(a)),.04*u+.013)
            arc(gold,x,y-.051,head,r*.45,r*.468,.038)
        box(ivory,x,y,head+r+u,2.45*u,4.08*u,2.89*u)
    else:
        for i,(fac,d,m) in enumerate([(1.265,2,cap),(1.314,2.86,ivory),(1.37,4,cap)]):
            box(m,x,y,head+u*(.5+i),w*fac,u*d,u)
    box(cap,x,y,z+.024,w*1.32,.537,.048)

def cornice(name,span,y,z,height,bays,doric=True):
    """Layered entablature, triglyphs, guttae, dentils and modillions."""
    g.group(name,'Entablature','Derived bay rhythm, assumed mouldings','assumed')
    H=height
    for bot,up,ext,m in [(0,.068,.031,cap),(.063,.34,.012,stone),(.34,.375,.048,ivory),
       (.375,.406,.065,cap),(.405,.758,.001,stone),(.755,.784,.042,cap),(.784,.826,.062,ivory),
       (.826,.865,.099,recess),(.865,.908,.125,cap),(.908,.944,.16,ivory),(.944,.97,.145,cap),(.97,1,.186,ivory)]:
        box(m,0,y+H*.103,H*(bot+up)*.5+z,span+2*ext*H,(.209+2*ext)*H,H*(up-bot))
    step=(span-H*.44)/(2*bays)
    for j in range(2*bays+1):
        x=(j-bays)*step
        if doric:
            box(cap,x,y-.037*H,z+.581*H,.21*H,.08*H,H*.343)
            for offset in [-1,0,1]:
                box(ivory,x+offset*.064*H,y-.08*H,z+.581*H,.044*H,.046*H,.349*H)
            box(ivory,x,y-.071*H,z+.335*H,H*.235,H*.064,H*.024)
            for k in range(6):
                box(ivory,x+(k-2.5)*.036*H,y-.071*H,z+.306*H,.021*H,.043*H,.035*H)
        else:
            box(cap,x,y-.04*H,z+.583*H,.205*H,.089*H,.305*H)
            disc(ivory,x,y-.087*H,z+.583*H,H*.078,H*.039,16)
        for k in range(5 if j<2*bays else 1):
            box(ivory,x+k*step/5,y-.098*H,z+.848*H,.062*H,.103*H,.079*H)
        box(cap,x,y-.12*H,z+.833*H,H*.183,H*.112,H*.07)

def pediment(name,width,y,z,rise):
    w=width/2
    h=min(rise/9,width*.0125)
    g.group(name,'Pediment','Roof profile and fascia from schedule','derived')
    prism(stone,[(-w,z),(w,z),(0,z+rise)],y,y+.39)
    for s in (-1,1):
        for down,d,t,m in [(1.54,.31,.192,recess),(1.29,.487,.49,cap),(.91,.596,.336,ivory),(.53,.657,.356,cap)]:
            beam(m,(0,y-.046,z+rise-h*down),(s*w,y-.046,z-h*down),h*t,d)
        for x in np.linspace(.28,w*.948,round(w/.263)):
            zz=z+rise*(1-x/w)-1.877*h
            if zz>z:box(cap,s*x,y-.066,zz,.122,.234,.36*h)
        box(ivory,s*(w-.475),y-.071,z-.04,.998,.71,.22)
    box(ivory,0,y-.069,z-.07,2*w+.3,.65,.162)

def stairs(name,width,run,base,top,start_y,count=12,cheeks=True):
    if run<=0 or top<=base or count<1:raise ValueError('Invalid stair run')
    g.group(name,'Stairs','Stair envelope / tread division','derived')
    d=run/count;step=(top-base)/count
    for j in range(count):
        h=(j+1)*step;y=start_y+(j+.5)*d
        box(pave,0,y,base+h*.5,width,d,h)
        box(cap,0,y-.47*d,base+h-.17*step,width+.005,d*.158,.327*step)
        for x in np.arange(-width/2+1.33+j%2*.691,width/2,1.38):
            box(recess,x,y,base+h,.006,d-.011,.002)
    if cheeks:
        for sign in [-1,1]:
            localx=sign*(width/2+.37)
            beam(cap,(localx,start_y,base+.14),(localx,start_y+run,top+.142),.736,.235)
            for j in range(count):
                box(pave,localx,start_y+(j+.5)*d,base+(j+1)*step/2,.68,d,(j+1)*step)

