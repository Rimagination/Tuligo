"""Static landscape figures. Local +X is forward, Z is up, dimensions are metres."""
import math

import numpy as np
from shapely import MultiPoint, affinity, box, union_all

from ..modeling import _skin, loft
from . import arch_mesh as mesh


COATS = [(193,69,37), (40,99,105), (245,229,191), (232,159,47),
         (38,65,101), (154,57,61), (83,139,159), (243,235,212)]


def figure(pose, size, coat, phase, variant):
    """Pose the hips and supporting legs first. Arms swing opposite the lead foot."""
    def form(material, rings):
        loft(material, np.array(rings)*size, segments=10)

    def limb(material, start, end, r1, r2):
        start, end = np.array(start), np.array(end)
        axis = end - start
        axis /= np.linalg.norm(axis)
        u = np.cross(axis,np.eye(3)[np.argmin(abs(axis))])
        u /= np.linalg.norm(u)
        a = np.arange(8)[:,None] * math.tau/8
        ring = np.cos(a)*u + np.sin(a)*np.cross(axis,u)
        # Overlap the adjoining ends slightly at the elbow and knee.
        rings = [start-.35*r1*axis+r1*ring, end+.4*r2*axis+r2*ring]
        _skin(material, np.array(rings)*size, True)

    hip = dict(sit=.54, jog=.83, walk=.89, stretch=.88, talk=.91)[pose]
    lean = dict(sit=(.02,.125,-.034,.065)[variant], jog=.145, walk=.04, stretch=0, talk=.01)[pose]
    form("Trousers",[(hip-.09,0,0,.089,.129),(hip,0,0,.121,.168),(hip+.1,0,0,.10,.141)])
    form(coat,[(hip+.025,0,0,.133,.178),(hip+.19,.38*lean,0,.113,.148),
               (hip+.39,.84*lean,0,.139,.192),(hip+.48,lean,0,.111,.202),
               (hip+.53,lean,0,.072,.096)])
    head = lean+.035
    form("Skin",[(hip+.48,lean,0,.057,.055),(hip+.61,head,0,.056,.052)])
    form("Skin",[(hip+.585,head+.035,0,.042,.052),(hip+.654,head+.01,0,.096,.083),
                 (hip+.743,head,0,.10,.089),(hip+.784,head,0,.079,.068)])
    form("Hair",[(hip+.64,head-.063,0,.048,.068),(hip+.732,head-.009,0,.115,.107),
                 (hip+.8,head,0,.093,.084),(hip+.833,head,0,.034,.035)])
    if variant == 1:
        form("Hair",[(hip+.52,head-.145,0,.039,.036),(hip+.66,head-.11,0,.07,.063),
                     (hip+.747,head-.095,0,.057,.043)])
    elif variant == 2:
        form("Cap",[(hip+.736,head,0,.12,.115),(hip+.794,head,0,.112,.108),
                    (hip+.85,head-.016,0,.06,.06)])
        form("Cap",[(hip+.726,head+.111,0,.086,.096),(hip+.746,head+.111,0,.082,.094)])
    elif variant == 3:
        form("Hair",[(hip+.758,head-.081,0,.034,.04),(hip+.824,head-.086,0,.064,.062),
                     (hip+.88,head-.09,0,.028,.032)])
    for side in (-1,1):
        lead = side*phase
        y = .09*side
        shoulder = (lean,.181*side,hip+.461)
        if pose == "sit":
            spread = (1.22,.89,1.56,1.08)[variant]
            ankle, knee = (.46+.074*lead,spread*y,.082), (.412,spread*y,.529)
            elbow, hand = (lean+.052,2.16*y,.705), (.344,spread*y,.633)
            if variant == 1:
                hand = (.37,.55*y,.646)
            elif variant == 2 and lead > 0:
                elbow, hand = (-.162,2.56*y,.774), (-.114,3.59*y,.492)
        else:
            if pose == "jog":
                ankle = (.15,y,.082) if lead > 0 else (-.465,y,.324)
                elbow = (lean-.215*lead,2.4*y,hip+.245)
                hand = (elbow[0]+.225,2.06*y,hip+.32-.119*lead)
            elif pose == "walk":
                ankle = (.217*lead,y,.082 if lead > 0 else .115)
                elbow = (lean-.108*lead,2.5*y,hip+.184)
                hand = (elbow[0]+.068-.135*lead,2.61*y,hip-.038)
            elif pose == "stretch":
                ankle = (.04*lead,2.62*y,.082)
                reach = math.radians((39,62,31,53)[variant] + lead*7)
                elbow = (.025, side*(.181+.30*math.cos(reach)), hip+.461+.30*math.sin(reach))
                hand = (.056, side*(.181+.57*math.cos(reach)), hip+.461+.57*math.sin(reach))
            else:
                ankle = (.073*lead,1.35*y,.082)
                elbow = (.06,2.55*y,hip+.172)
                hand = (.311,1.70*y,hip+.235) if lead > 0 else (.079,2.63*y,hip-.101)
            # Two equal leg segments, with the knee bending toward +X.
            axis = np.array(ankle) - [0,y,hip]
            length = np.linalg.norm(axis)
            forward = np.array([-axis[2],0,axis[0]])
            forward /= np.linalg.norm(forward)
            knee = np.array([0,y,hip]) + .5*axis + forward*math.sqrt(.421**2-(length/2)**2)
        limb("Trousers",(0,y,hip),knee,.088,.063)
        limb("Trousers",knee,ankle,.063,.041)
        x,fy,z = ankle
        form("Shoes",[(z-.082,x+.056,fy,.126,.051),(z-.038,x+.056,fy,.136,.056),
                      (z+.019,x+.002,fy,.069,.046)])
        limb(coat,shoulder,elbow,.068,.049)
        limb("Skin",elbow,hand,.045,.032)
        limb(coat,elbow, .47*np.array(hand)+.53*np.array(elbow),.052,.047)
        x,hy,hz = hand
        form("Skin",[(hz-.056,x,hy,.025,.026),(hz,x,hy,.043,.039),(hz+.045,x,hy,.025,.024)])


def visitors(doc, areas, trees, xy, description):
    groups = doc.get("visitors",{})
    if not isinstance(groups,dict) or groups.keys() - {"walk","jog","stretch","talk","sit"}:
        raise ValueError("Use visitor groups walk, jog, stretch, talk or sit")
    if not groups:
        return {}
    colors = dict(Hair=(43,34,29), Skin=(198,137,94), Cap=(248,235,204),
                  Trousers=(45,53,63), Shoes=(57,47,38))
    colors.update({f"Coat_{i}":rgb for i,rgb in enumerate(COATS)})
    for name, color in colors.items():
        mesh.paint(name,((np.array(color)/255)**2.2).tolist(),.85)
    scale, unit = doc["concept_scale"],doc["unit"]
    benches = doc.get("benches",[])
    seats = []
    for x,y,angle,length in benches:
        a,b = length*unit*.5, 1.3*unit
        seats.append(affinity.rotate(box(x-a,y-b,x+a,y+b),angle))
    ground = areas["paved"].union(areas["lawn"]).difference(areas["beds"]).difference(union_all(seats))
    trunks = np.array([xy([x,y]) for x,y,_ in trees]).reshape(-1,2)
    rng = np.random.default_rng([doc["seed"], 92])
    placed = []
    for pose, entries in groups.items():
        for item in entries:
            if len(item) != 3 or not all(math.isfinite(v) for v in item):
                raise ValueError(f"Invalid {pose} visitor placement")
            if pose == "sit":
                index,offset,side = item
                if type(index) is not int or not 0 <= index < len(benches) or side not in (-1,1):
                    raise ValueError("Specify a bench index, a lateral offset in metres and a side (+1 or -1)")
                x,y,angle,length = benches[index]
                if abs(offset)+.235 > length*unit*scale/2 or 2.6*unit*scale < .34:
                    raise ValueError(f"Visitor does not fit bench {index}")
                a = -math.radians(angle)
                along = np.array([math.cos(a),math.sin(a)])
                forward = side*np.array([along[1],-along[0]])
                pos = xy([x,y]) + offset*along + (1.3*unit*scale-.25)*forward
                angle += side*90
                size = 1.
            else:
                x,y,angle = item
                pos = xy([x,y])
                size = rng.uniform(.92,1.067)
            if any(np.linalg.norm(pos-other)<.61 for other in placed) or (
                    np.linalg.norm(trunks-pos,axis=1)<.65).any():
                raise ValueError(f"Crowded visitor placement: {pose} {item}")
            mesh.local(-math.radians(angle),*pos,0)
            name = f"Visitor_{len(placed):03d}_{pose}"
            mesh.group(name,"ParkVisitor",description)
            figure(pose,size,f"Coat_{rng.integers(len(COATS))}",rng.choice([-1,1]),len(placed)%4)
            shoes = np.concatenate(mesh.parts[name]["Shoes"]).reshape(-1,3)
            soles = shoes[shoes[:,2]<.001,:2]
            pixels = (soles-xy([0,0]))/[scale,-scale]
            if not ground.covers(MultiPoint(pixels).convex_hull):
                raise ValueError(f"Visitor shoe off path or lawn: {pose} {item}")
            placed.append(pos)
    return {pose:len(items) for pose,items in groups.items()}
