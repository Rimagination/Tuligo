"""Independent industrial design plates. No renderer, mesh or recipe is read here."""
import os
from pathlib import Path
from PIL import Image, ImageDraw
from tuligo import api
from tuligo.engine.camera import save
from math import sin,cos,radians

ROOT=Path(os.environ['TULIGO_LAB'])
class Elevation:
    def __init__(self,subject,name,w,h,span,z,az,el=0):
        self.name=name
        self.path=ROOT/subject/'design-v1'
        self.path.mkdir(exist_ok=True,parents=True)
        self.image=Image.new('RGBA',(w,h),(255,255,255,0))
        self.ink=ImageDraw.Draw(self.image)
        self.pos=lambda x,y:(round(w/2+x*w/span),round(h/2+(z-y)*w/span))
        self.w=w/span
        self.center=z
        lens=1600.
        d=span*.001*lens/36.
        self.shot=dict(eye_m=[d*cos(radians(az))*cos(radians(el)),d*sin(radians(az))*cos(radians(el)),
                              z/1000+d*sin(radians(el))],target_m=[0,0,z/1000],sensor_mm=36.,
                       lens_mm=lens,height_ratio=h/w)
    def outline(self,points,color):
        self.ink.polygon([self.pos(*p) for p in points],fill=color)
    def rect(self,x0,y0,x1,y1,r,color,edge=None):
        self.ink.rounded_rectangle([self.pos(x0,y1),self.pos(x1,y0)],round(r*self.w),fill=color,outline=edge,width=2)
    def circle(self,r,color):
        self.ink.ellipse([self.pos(-r,self.center+r),self.pos(r,self.center-r)],color)
    def publish(self,caption):
        photo=self.path/(self.name+'.png')
        self.image.save(photo)
        api.reference(photo,self.path/self.name,shot=self.shot,source=caption,origin='concept')

def planter():
    p=Elevation('planter','elevation',768,704,285,102.5,-90)
    outline=[(77,0),(81,3),(82,13),(87,17),(89,22),(89,26),(94,30),(98,38),
             (105,52),(112,72),(117,94),(120,119),(120,135),(119,150),(116,162),
             (112,174),(110,183),(111,189),(117,192),(118,199),(115,204),(112,205)]
    p.outline(outline+ [(-x,y) for x,y in reversed(outline)],'#297c78')
    for i in range(-11,12):
        factor=sin(i*3.141593/24)
        p.ink.line([p.pos(x*factor,y) for x,y in outline[6:15]],fill='#6bad9d',width=2)
    p.rect(-117,192,117,205,5,'#82b7a5')
    p.rect(-81,0,81,13,3,'#bb8054')
    p.rect(-86,14,86,17,1,'#674023')
    p.publish('P-01 / wheel-thrown celadon, 240 x 205 mm, upright flutes, rolled rim and raw foot')
    p=Elevation('planter','plan',768,768,285,102.5,-90,89.85)
    for r,col in [(120,'#17665f'),(118,'#549b89'),(114,'#c1d9bb'),(106,'#1a5957'),
                  (96,'#28615b'),(80,'#4b9285'),(14,'#694631'),(12,(255,255,255,0))]:
        p.circle(r,col)
    p.publish('P-02 / overhead plan with 24 mm clear center through-hole, 212 mm throat')

def sofa():
    wood='#633e2a'
    fabric='#c38651'
    seam='#995b32'
    p=Elevation('sofa','elevation',1152,600,2200,432,-90)
    for sign in [-1,1]:
        p.outline([(sign*x,z) for x,z in [(820,0),(864,0),(849,147),(784,147)]],wood)
    p.rect(-895,144,895,203,12,wood)
    p.rect(-911,201,911,281,32,seam)
    for s in [-1,1]:
        x=366*s
        p.rect(x-361,348,x+361,865,83,fabric,seam)
        p.rect(x-364,279,x+364,475,51,'#d99b60',seam)
        x=846*s
        p.rect(x-114,200,x+114,675,89,fabric,seam)
    p.rect(-692,464,-322,823,58,'#335948')
    p.rect(270,462,675,746,53,'#eee0bb')
    p.publish('S-01 / front, W1920 H865. Twin seats, rolled shoulders, exposed walnut rail, two accent pillows')
    p=Elevation('sofa','profile',704,640,1090,432,0)
    for s in [-1,1]:
        p.outline([(s*y,z) for y,z in [(329,0),(373,0),(356,147),(294,147)]],wood)
    p.rect(-416,144,416,203,12,wood)
    p.rect(-427,201,427,282,32,seam)
    p.rect(355,231,455,790,40,seam)
    p.outline([(155,613),(198,831),(221,858),(256,865),(342,851),(390,821),(401,779),(385,622)],fabric)
    p.outline([(-91,629),(-35,795),(0,827),(66,818),(126,804),(143,768),(105,616)],'#335948')
    p.rect(-455,200,449,675,84,fabric,seam)
    p.publish('S-02 / side, D910, seat height 475, arm crest 675, swept backrest and tapered legs')

if __name__=='__main__':
    planter()
    sofa()
