"""Local, orthographic plan renderer. All dimensions except output pixels use the drawing's units."""
import math

import cv2
import numpy as np
from PIL import Image, ImageDraw, ImageFont
from shapely import LineString, Point, Polygon, get_parts

from .landscape import spline
from .park_trees import PALETTE


def noise(rng, size, pitch):
    w, h = size
    samples = (max(2, round(h/pitch)), max(2, round(w/pitch)))
    return cv2.resize(rng.standard_normal(samples, dtype=np.float32), size, interpolation=cv2.INTER_CUBIC)


def byte(values):
    return np.clip(values, 0, 255).astype(np.uint8)


def toned(color, variation):
    a = np.empty((*variation.shape, 3), dtype=np.uint8)
    for i, c in enumerate(color):
        a[:, :, i] = byte(variation + c)
    return Image.fromarray(a)


class Canvas:
    def __init__(self, doc, width, height):
        self.rng = np.random.default_rng(doc["seed"])
        # Isotropic fit. Use the same transform for the satellite, linework and labels.
        factor = min(2., max(1., math.sqrt(5_400_000 / (width*height))))
        self.size = w, h = (round(width*factor), round(height*factor))
        x, y, cw, ch = doc["crop"]
        self.scale = min(w/cw, h/ch)
        self.origin = np.array([(w-cw*self.scale)/2, (h-ch*self.scale)/2]) - np.array([x, y])*self.scale
        self.unit = doc["unit"] * self.scale

    def xy(self, p):
        return np.rint(np.asarray(p)*self.scale + self.origin).astype(np.int32)

    def pixels(self, width):
        return max(1, round(width * self.unit))

    def mask(self, geom):
        buf = np.zeros(self.size[::-1], np.uint8)
        for p in get_parts(geom):
            if p.geom_type == "Polygon":
                rings = [self.xy(ring.coords) for ring in [p.exterior, *p.interiors]]
                cv2.fillPoly(buf, rings, 255, lineType=cv2.LINE_AA)
        return Image.fromarray(buf)

    def edge(self, img, geom, color, width):
        pen = ImageDraw.Draw(img, "RGBA")
        for p in get_parts(geom):
            if p.geom_type == "Polygon":
                for ring in [p.exterior, *p.interiors]:
                    pen.line(self.xy(ring.coords).ravel().tolist(), color, self.pixels(width), joint="curve")

    def shade(self, pitch):
        return noise(self.rng, self.size, max(1, self.unit*pitch))

    def base(self, rgb, red, doc):
        x, y, w, h = doc["crop"]
        # Neutralise the original thick annotation under the finer plot stroke.
        neutral = rgb.copy()
        band = cv2.dilate(red, np.ones((3, 3), np.uint8)) != 0
        neutral[band] = (153, 163, 114)
        img = Image.new("RGB", self.size, (248, 247, 242))
        sat = Image.fromarray(neutral).resize((round(w*self.scale), round(h*self.scale)), Image.Resampling.BICUBIC)
        img.paste(Image.blend(Image.new("RGB", sat.size, (255, 254, 252)), sat, .315), tuple(self.xy([x,y])))
        context = doc.get("context", {})
        pen = ImageDraw.Draw(img, "RGBA")
        if "water" in context:
            water = Polygon(context["water"])
            if not water.is_valid:
                raise ValueError("Invalid context water outline")
            self.edge(img, water, (169, 182, 110, 145), 22)
            self.edge(img, water, (183, 195, 131, 175), 10)
            wet = self.mask(water)
            depth = cv2.distanceTransform(np.asarray(wet), cv2.DIST_L2, 3)
            pigment = 5*self.shade(16)+2*self.shade(2) - 24*np.exp(-depth/(6*self.unit))
            img.paste(toned((156, 188, 199), pigment), mask=wet)
            self.edge(img, water, (78, 116, 122, 170), .6)
            for x0,y0 in self.rng.uniform(water.bounds[:2], water.bounds[2:], (550, 2)):
                if water.contains(Point(x0, y0)):
                    u,v = self.xy([x0,y0])
                    pen.line((u,v,u+self.rng.uniform(1,7)*self.unit,v-.4*self.unit),(249,249,239,82),self.pixels(.25))
            # Riparian plants belong to the context, separate from the proposed tree count.
            bank = water.buffer(4*doc["unit"]).exterior
            for t in np.arange(0,bank.length,doc["unit"]*3.2):
                pt = np.array(bank.interpolate(t).coords[0])
                x0,y0 = self.xy(pt + self.rng.normal(0,2.3,2)*doc["unit"])
                r = self.unit*self.rng.uniform(2.8,7.6)
                tint = int(self.rng.uniform(100,176))
                pen.ellipse((x0-r,y0-r,x0+r,y0+r),(tint,tint+14,tint-39,98))
                for _ in range(15):
                    u,v = self.rng.normal([x0,y0], r*.58)
                    a = self.unit*self.rng.uniform(.55,1.7)
                    pen.ellipse((u-a,v-a,u+a,v+a),(233,235,195,74))
        roads = []
        for item in context.get("roads", []):
            axis = LineString(spline(item["points"]))
            roads.append((axis, item["width"]))
        for margin, color in [(7, (170,165,151,148)), (6.1, (250,249,244,245)),
                              (0, (160,157,147,145)), (-1, (212,210,210,248))]:
            for axis, width in roads:
                if width+margin > 0:
                    pen.line(self.xy(axis.coords).ravel().tolist(), color, max(1, round((width+margin)*self.scale)), joint="curve")
        for axis, width in roads:
            if width < 24:
                continue
            lanes = axis
            for other, span in roads:
                if other is not axis:
                    lanes = lanes.difference(other.buffer(span*.72))
            for lane in get_parts(lanes):
                pts = self.xy(lane.coords).ravel().tolist()
                pen.line(pts, (255,254,248,230), self.pixels(3 if width > 50 else .85))
                if width > 50:
                    pen.line(pts, (178,182,137,245), self.pixels(2.2))
                for sign in (-1,1):
                    offset = lane.offset_curve(width*sign*.25)
                    for t in np.arange(0, offset.length, doc["unit"]*11):
                        a, b = (list(offset.interpolate(d).coords[0]) for d in (t,t+4*doc["unit"]))
                        pen.line(self.xy([a,b]).ravel().tolist(),(253,252,247,175),self.pixels(.55))
        for roof in context.get("roofs", []):
            pts = self.xy(roof)
            pen.polygon((pts+self.pixels(5)).ravel().tolist(), (97,94,82,48))
            pen.polygon(pts.ravel().tolist(), (255,255,255,121), (117,108,94,96), self.pixels(.5))
            if len(pts) == 4:
                for f in (.18,.78):
                    a = (1-f)*pts[0]+f*pts[1]
                    b = (1-f)*pts[3]+f*pts[2]
                    pen.line([tuple(a),tuple(b)],(145,142,134,62),self.pixels(.48))
                pen.line([tuple((pts[0]+pts[3])*.5),tuple((pts[1]+pts[2])*.5)],
                         (255,255,255,205),self.pixels(.95))
        return img

    def ground(self, areas):
        # Pigments vary at brush, paper and grain scales. A darker fringe defines the lawn.
        s = self.unit
        turf = 8*self.shade(24) + 5*self.shade(6) + 3*self.shade(1.8)
        img = toned((166,176,99), turf)
        lawn = self.mask(areas["lawn"])
        dist = cv2.distanceTransform(np.asarray(lawn), cv2.DIST_L2, 3)/s
        img.paste(toned((222,227,137), turf*.66-29*np.exp(-dist/14)), mask=lawn)
        img.paste(toned((126,145,66), turf), mask=self.mask(areas["beds"]))
        self.edge(img, areas["paved"], (59,62,24,68), 2.5)
        for key, color, spacing in [("deck",(216,188,151),1.55), ("walk",(241,237,227),5.5)]:
            geom = areas[key]
            if geom.is_empty:
                continue
            material = toned(color, turf*.38)
            pen = ImageDraw.Draw(material,"RGBA")
            w, h = material.size
            for k in np.arange(-h*.38, w, max(spacing*s, 2)):
                pen.line((k,0,k+h*.38,h), (125,94,64,46 if key=="deck" else 22), self.pixels(.23))
            if key == "walk":
                for k in np.arange(0,h+w*.38,max(4*s, 2)):
                    pen.line((0,k,w,k-w*.38), (132,116,99,17), self.pixels(.22))
            img.paste(material, mask=self.mask(geom))
            self.edge(img, geom, (97,81,53,188), .58)
            self.edge(img, geom.buffer(-1.05*s/self.scale), (255,255,250,221), .62)
        return img

    def understory(self, img, areas, trees):
        # Low, overlapping shrubs tie crowns into continuous planting beds.
        layer = img.copy()
        pen = ImageDraw.Draw(layer,"RGBA")
        rng = self.rng
        for x,y,r in trees:
            px,py = self.xy([x,y])
            radius = r*self.scale
            for _ in range(8):
                a = rng.uniform(0,math.tau)
                u = px + radius*math.cos(a)
                v = py + radius*math.sin(a)
                size = radius*rng.uniform(.28,.74)
                value = int(rng.uniform(82,151))
                pen.ellipse((u-size,v-size,u+size,v+size),(value,value+17,value-39,117))
                for _ in range(22):
                    cx,cy = rng.normal([u,v],size*.61)
                    w = self.unit*rng.uniform(.35,1.65)
                    pen.ellipse((cx-w,cy-w,cx+w,cy+w),(223,224,147,65))
        img.paste(layer,mask=self.mask(areas["green"].difference(areas["lawn"])))

    def furniture(self, img, doc, areas):
        pen = ImageDraw.Draw(img, "RGBA")
        s = self.unit
        for x,y,angle,length in doc.get("benches", []):
            a = math.radians(angle)
            dx,dy = math.cos(a), math.sin(a)
            pos = np.array([x,y])
            for k, color, thick in [(1,(60,49,37,96),3.9),(0,(92,66,47,255),3.1),
                                    (0,(186,128,79,255),2.15),(-.78,(255,231,178,245),.35)]:
                middle = self.xy(pos) + s*k*np.array([-dy,dx])
                span = np.array([dx,dy])*s*length*.5
                pen.line([tuple(middle-span),tuple(middle+span)], color, self.pixels(thick))
        # Small clustered plan silhouettes with shared lighting direction.
        palette = [(76,80,80),(130,65,42),(252,248,233),(90,95,68),(98,126,138),(193,121,58)]
        for field,count in [(areas["paved"],105), (areas["lawn"],32)]:
            if field.is_empty:
                continue
            pts = self.rng.uniform(field.bounds[:2], field.bounds[2:], (count*12,2))
            drawn = 0
            for p in pts:
                if drawn >= count:
                    break
                if not field.contains(Point(p)):
                    continue
                for j in range(int(self.rng.choice([1,1,2,2,3]))):
                    px,py = self.xy(p)
                    u,v = px+s*j*1.95, py+s*self.rng.uniform(-1,1)
                    r = self.rng.uniform(.52,.84)*s
                    color = palette[self.rng.integers(len(palette))]
                    pen.line((u,v,u+1.55*s,v+2.6*s), (65,56,41,82), self.pixels(1))
                    pen.ellipse((u-r,v-.82*r,u+r,v+.82*r),color,(69,56,36,154),1)
                    pen.ellipse((u-r*.59,v-r*.88,u+r*.48,v+r*.18),(66,52,43,236))
                    drawn += 1

    def crown(self, radius, tint, branches):
        """A scalloped canopy, with branch-scale clumps and broken leaf highlights."""
        rng = self.rng
        r = max(3., radius*self.scale)
        mid = math.ceil(1.25*r)
        dim = mid*2+1
        size = (dim,dim)
        y,x = (np.indices((dim,dim), dtype=np.float32) - mid)/r
        a = np.arctan2(y,x)
        d = np.hypot(y,x)
        phase = rng.uniform(0, 2*math.pi, 3)
        edge = .95+.038*np.sin(5*a+phase[0])+.051*np.sin(8*a+phase[1])+.025*np.sin(17*a+phase[2])
        mass = noise(rng,size,max(2,r*.22))
        leaf = noise(rng,size,max(1,r*.055))
        grain = noise(rng,size,1)
        profile = edge-d+.031*mass+.039*leaf+.016*grain
        z = np.sqrt(np.maximum(0,1-d*d))
        light = 22*z-11*x-15*y-15 + 10*mass + 10*leaf + 6*grain
        light += 13*np.maximum(0,leaf+.6*mass-.72)
        light -= 27*np.exp(-np.maximum(profile,0)*21)
        foliage = toned(tint,light)
        pen = ImageDraw.Draw(foliage,"RGBA")
        if branches:
            for i in range(11):
                theta = i*math.tau/11+rng.uniform(-.11,.11)
                start = (mid,mid)
                for j in range(1,5):
                    length = r*(j*.18+rng.uniform(0,.06))
                    theta += rng.uniform(-.16,.16)
                    end = (mid+math.cos(theta)*length,mid+math.sin(theta)*length)
                    pen.line([start,end], (255,251,221,132-j*20), self.pixels(.36))
                    start = end
        for p,q in rng.uniform(-.85,.85,(int(r*1.6),2)):
            u,v = mid+p*r, mid+q*r
            pen.line((u,v,u+.04*r,v-.023*r),(255,253,206,85), self.pixels(.36))
        alpha = Image.fromarray(byte((profile*r+.6)*255))
        return foliage, alpha

    def forest(self, img, trees):
        rng = self.rng
        shadow = Image.new("L",self.size)
        canopy = Image.new("RGBA",self.size)
        for index,(x,y,r) in sorted(enumerate(trees), key=lambda item: item[1][2]):
            color = PALETTE[rng.integers(len(PALETTE))]
            patch, mask = self.crown(r,color,index%5==0)
            px,py = self.xy([x,y])-patch.width//2
            offset = int(.42*r*self.scale)
            shadow.paste(255,(px+offset,py+round(1.35*offset)),mask)
            canopy.paste(patch,(px,py),mask=mask)
        for blur, intensity in [(3.6,.21),(.8,.23)]:
            shade = cv2.GaussianBlur(np.asarray(shadow),(0,0),max(.5,blur*self.unit))
            img.paste((42,48,24),mask=Image.fromarray(byte(shade*intensity)))
        img.paste(canopy,mask=canopy.getchannel("A"))

    def labels(self, img, items, font):
        if not items:
            return
        for face in ([font] if font else ["msyh.ttc","NotoSansCJK-Regular.ttc","PingFang.ttc","NotoSansSC-VF.ttf"]):
            try:
                style = ImageFont.truetype(face, self.pixels(8.75))
                break
            except OSError:
                continue
        else:
            raise ValueError("Specify --font with an installed CJK font for landscape labels")
        pen = ImageDraw.Draw(img,"RGBA")
        for item in items:
            text = item["text"]
            if item.get("leader"):
                line = self.xy(item["leader"])
                pen.line(line.ravel().tolist(),(57,47,35,205),self.pixels(.46))
                x,y = line[-1]
                r = self.unit
                pen.ellipse((x-r,y-r,x+r,y+r),(62,53,36))
            pad = self.pixels(2)
            x0,y0,x1,y1 = style.getbbox(text)
            label = Image.new("RGBA",(x1-x0+2*pad,y1-y0+2*pad))
            ink = ImageDraw.Draw(label)
            ink.text((pad-x0,pad-y0),text,font=style,fill=(38,35,23,255),
                     stroke_width=self.pixels(.69),stroke_fill=(255,253,232,178))
            if item.get("angle"):
                label = label.rotate(-item["angle"],resample=Image.Resampling.BICUBIC,expand=True)
            pos = self.xy(item["at"])-np.array(label.size)//2
            img.paste(label,tuple(pos),label)


def render(rgb, red, mask, site, areas, trees, doc, width, height, font):
    canvas = Canvas(doc,width,height)
    base = canvas.base(rgb,red,doc)
    park = canvas.ground(areas)
    canvas.understory(park,areas,trees)
    canvas.furniture(park,doc,areas)
    canvas.forest(park,trees)
    # Composite through the original unsimplified interior. Context is independent of the park.
    x,y,w,h = doc["crop"]
    clip = Image.fromarray(mask*255).resize((round(w*canvas.scale),round(h*canvas.scale)),Image.Resampling.NEAREST)
    stencil = Image.new("L",canvas.size)
    stencil.paste(clip,tuple(canvas.xy([x,y])))
    base.paste(park, mask=stencil)
    # The line itself is graphic notation, centred within the original pen band.
    distance = cv2.distanceTransform(1-mask,cv2.DIST_L2,3)
    pen_half = float(np.median(distance[red != 0]))
    stroke = site.simplify(min(2.35,pen_half*.8)).buffer(pen_half*.8,join_style="mitre")
    canvas.edge(base,stroke,(182,43,32,239),2.05)
    grain = canvas.shade(.36)*3.6 + canvas.shade(1.1)*2.2
    paper = np.array(base)
    for i in range(3):
        paper[:,:,i] = byte(paper[:,:,i]+grain)
    final = Image.fromarray(paper)
    clean = final.resize((width,height),Image.Resampling.LANCZOS)
    canvas.labels(final,doc.get("labels",[]),font)
    annotated = final.resize((width,height),Image.Resampling.LANCZOS) if doc.get("labels") else clean
    return clean, annotated
