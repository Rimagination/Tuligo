use serde_json::{json, Value};
use std::{
    f64::consts::{PI, TAU},
    fs,
};
type P = [f64; 3];
const O: P = [0.; 3];
struct Kit {
    parts: Vec<Value>,
    mats: Value,
}
fn polar(r: f64, a: f64, z: f64) -> P {
    [r * a.cos(), r * a.sin(), z]
}
fn grad(n: i32) -> impl Iterator<Item = f64> {
    (0..=n).map(move |i| i as f64 / n as f64)
}
fn shot(eye: P, target: P, lens: f64) -> Value {
    json!({"eye_m":eye,"target_m":target,"lens_mm":lens})
}
impl Kit {
    fn new() -> Self {
        let mut k = Kit {
            parts: vec![],
            mats: json!({}),
        };
        for (m, c, a, b) in [
            ("Gold", [0.94, 0.49, 0.128], 0.86, 0.225),
            ("Ivory", [0.95, 0.832, 0.596], 0.06, 0.32),
            ("Ink", [0.009, 0.022, 0.039], 0.33, 0.28),
            ("Red", [0.81, 0.054, 0.018], 0.18, 0.235),
            ("Rubber", [0.012, 0.021, 0.035], 0.03, 0.56),
            ("Porcelain", [0.95, 0.93, 0.84], 0.04, 0.25),
            ("Glass", [0.003, 0.01, 0.022], 0.35, 0.145),
            ("Sun", [1., 0.47, 0.025], 0.22, 0.23),
            ("Lagoon", [0.009, 0.343, 0.368], 0.24, 0.26),
        ] {
            k.mat(m, c, a, b)
        }
        k
    }
    fn mat(&mut self, m: &str, c: P, metal: f64, rough: f64) {
        self.mats[m] = json!({"color":c,"roughness":rough,"metallic":metal})
    }
    fn add(&mut self, name: &str, m: &str, kind: &str, p: P, params: Value) {
        let id = format!("{}_{:03}", name, self.parts.len());
        self.parts
            .push(json!({"name":id,"kind":kind,"material":m,"origin":p,"params":params}))
    }
    fn oval(&mut self, n: &str, m: &str, p: P, r: P) {
        let s = if r.iter().copied().fold(0., f64::max) > 0.21 {
            64
        } else {
            24
        };
        self.add(n, m, "oval", p, json!({"radii":r,"segments":s,"steps":s/8}))
    }
    fn bead(&mut self, n: &str, m: &str, p: P, r: f64) {
        self.oval(n, m, p, [r; 3])
    }
    fn block(&mut self, n: &str, m: &str, p: P, size: P) {
        self.add(n, m, "box", p, json!({"size":size}))
    }
    fn turned(&mut self, n: &str, m: &str, p: P, x: &[[f64; 2]], s: i32) {
        self.add(
            n,
            m,
            "loft",
            p,
            json!({"sections":x,"segments":s,"subdivisions":1}),
        )
    }
    fn cyl(&mut self, n: &str, m: &str, p: P, r: f64, h: f64) {
        self.add(
            n,
            m,
            "cylinder",
            p,
            json!({"height":h,"radius":r,"segments":if r>0.18 {128}else{32}}),
        )
    }
    fn wire(&mut self, n: &str, m: &str, x: &[P], r: f64) {
        self.add(n,m,"sweep",O,json!({"path":x,"radius":r,"segments":if r>0.07 {36} else {12},"subdivisions":if x.len()>2 && x.len()<14 {6} else {1}}))
    }
    fn ring(&mut self, m: &str, p: P, r: f64, t: f64) {
        self.wire(
            "Rim",
            m,
            &grad(96)
                .map(|u| [p[0] + r * (TAU * u).cos(), p[1] + r * (TAU * u).sin(), p[2]])
                .collect::<Vec<_>>(),
            t,
        )
    }
    fn sheet(&mut self, n: &str, m: &str, g: Vec<Vec<P>>, t: f64, sub: usize) {
        self.add(
            n,
            m,
            "surface",
            O,
            json!({"grid":g,"thickness_m":t,"duplex":[[0,0,1,1],[0,0,1,1]],"subdivisions":sub}),
        )
    }
    fn project(&self, floor: P, exp: f64, cameras: Vec<Value>) -> Value {
        let views: Vec<_> = cameras
            .iter()
            .map(|s| json!({"shot":s,"width":1600,"height":1200,"spp":192}))
            .collect();
        let mut colors = self.mats.clone();
        colors
            .as_object_mut()
            .unwrap()
            .retain(|m, _| self.parts.iter().any(|p| p["material"] == m.as_str()));
        json!({
            "model":{"metres_per_unit":1,"materials":colors,"parts":self.parts},
            "views":views,
            "art":{"exposure":exp,"fill":0.24,"contrast":1.06,"bloom":0.016,"grain":0,"studio_set":{"floor_rgb":floor,"roughness":0.68},
                "softboxes":[
                    {"azimuth_deg":-145,"elevation_deg":44,"radiance":[12.7,11.45,9.72],"size_deg":[36,45]},
                    {"azimuth_deg":-37,"elevation_deg":28,"radiance":[3.2,3.66,4.65],"size_deg":[27,43]},
                    {"azimuth_deg":115,"elevation_deg":47,"radiance":[9.3,10.1,12.7],"size_deg":[39,24]},
                    {"azimuth_deg":-96,"elevation_deg":8,"radiance":[3.,2.83,2.65],"size_deg":[6,36]}
                ]
            }
        })
    }
}
// Rounded shell. Horizontal rings follow a superellipse.
fn shell(k: &mut Kit, n: &str, m: &str, p: P, r: P, power: f64) {
    let f = |x: f64| x.signum() * x.abs().powf(power);
    let grid = grad(28)
        .map(|v| {
            let h = (v - 0.5) * (PI - 0.001);
            grad(68)
                .map(|u| {
                    [
                        p[0] + r[0] * f(h.cos() * (TAU * u).cos()),
                        p[1] + r[1] * f(h.cos() * (TAU * u).sin()),
                        p[2] + r[2] * f(h.sin()),
                    ]
                })
                .collect()
        })
        .collect();
    k.sheet(n, m, grid, 0.005, 1)
}

fn face(k: &mut Kit, m: &str, p: P, r: f64, t: f64) {
    k.wire("Disk", m, &[p, [p[0], p[1] - t, p[2]]], r)
}
fn trim(k: &mut Kit, m: &str, p: P, r: f64, t: f64) {
    k.wire(
        "Band",
        m,
        &grad(96)
            .map(|u| [p[0] + r * (TAU * u).cos(), p[1], p[2] + r * (TAU * u).sin()])
            .collect::<Vec<_>>(),
        t,
    )
}
fn noise(i: i32) -> f64 {
    ((i as f64 * 432.126 + 23.).sin() * 4561.723).rem_euclid(1.)
}

mod atrium;
mod fiddle;
mod finishes;
mod flacon;
mod fuji;
mod guitar;
mod lotus;
mod orrery;
mod panda;
mod pilgrim;
mod plane;
mod radio;
mod valley;
mod villa;
mod watch;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args_os().skip(1);
    let output = std::path::PathBuf::from(args.next().ok_or("Expected a new output directory")?);
    if args.next().is_some() {
        return Err("Expected one output directory".into());
    }
    fs::create_dir(&output)?;
    let scenes: [(&str, fn() -> Value); 8] = [
        ("panda", panda::scene),
        ("flacon", flacon::scene),
        ("guitar", guitar::scene),
        ("watch", watch::scene),
        ("villa", villa::scene),
        ("plane", plane::scene),
        ("valley", valley::scene),
        ("radio", radio::scene),
    ];
    for (name, scene) in scenes {
        let path = output.join(format!("{name}.json"));
        let mut job = scene();
        finishes::apply(name, &mut job);
        fs::write(&path, serde_json::to_vec_pretty(&job)?)?;
        println!("{}", path.display());
    }

    let classics: [(&str, fn() -> Value); 6] = [
        ("pilgrim", pilgrim::scene),
        ("atrium", atrium::scene),
        ("lotus", lotus::scene),
        ("fiddle", fiddle::scene),
        ("fuji", fuji::scene),
        ("orrery", orrery::scene),
    ];
    for (name, scene) in classics {
        let path = output.join(format!("{name}.json"));
        fs::write(&path, serde_json::to_vec_pretty(&scene())?)?;
        println!("{}", path.display());
    }
    finishes::samples(&output)?;
    Ok(())
}
