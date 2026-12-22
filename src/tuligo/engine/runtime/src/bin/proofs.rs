use image::{
    codecs::jpeg::JpegEncoder,
    imageops::{crop_imm, resize, FilterType},
    RgbImage,
};
use serde_json::{json, Value};
use std::{
    env, fs,
    io::{BufWriter, Write},
};
fn save(img: &RgbImage, path: &str) {
    let temp = format!("{path}.{}.tmp", std::process::id());
    let file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temp)
        .unwrap();
    let result = (|| -> image::ImageResult<()> {
        let mut writer = BufWriter::with_capacity(64 * 1024, file);
        JpegEncoder::new_with_quality(&mut writer, 96).encode_image(img)?;
        writer.flush()?;
        drop(writer);
        fs::rename(&temp, path)?;
        Ok(())
    })();
    if let Err(error) = result {
        let _ = fs::remove_file(&temp);
        panic!("Could not publish {path}: {error}");
    }
}
fn measure(im: &RgbImage, b: [u32; 4]) -> Value {
    let [x0, y0, w, h] = b;
    let mut bins = [0u32; 256];
    let mut sums = [0f64; 6];
    let mut bad = 0;
    let mut deep = 0;
    let l = |x, y| {
        let c = im.get_pixel(x, y).0;
        (c[0] as f64 * 0.2126 + c[1] as f64 * 0.7152 + c[2] as f64 * 0.0722) / 255.
    };
    for y in y0..y0 + h {
        for x in x0..x0 + w {
            let c = im.get_pixel(x, y).0;
            let a = l(x, y);
            if a >= 0.985 {
                bad += 1;
            }
            if a <= 0.035 {
                deep += 1;
            }
            let sat = (*c.iter().max().unwrap() - *c.iter().min().unwrap()) as f64 / 255.;
            bins[(255. * a).round() as usize] += 1;
            sums[0] += a;
            sums[1] += sat;
            sums[2] += (c[1] as f64 - c[0] as f64) / 255.;
            if x > x0 && y > y0 && x + 1 < x0 + w && y + 1 < y0 + h {
                let d = [l(x + 1, y), l(x - 1, y), l(x, y + 1), l(x, y - 1)];
                sums[3] += ((a - d[0]).abs() + (a - d[2]).abs()) * 0.5;
                if d.iter().all(|t| a - *t > 0.235) {
                    sums[4] += 1.;
                }
            }
            sums[5] += (c[2] as f64 - c[0] as f64) / 255.;
        }
    }
    let count = (w * h) as f64;
    let quant = |p: f64| {
        let mut s = 0;
        for (i, b) in bins.iter().enumerate() {
            s += b;
            if s as f64 >= count * p {
                return i as f64 / 255.;
            }
        }
        1.
    };
    let q = |v: f64| (v * 1e6).round() / 1e6;
    json!({"mean":q(sums[0]/count),"chroma":q(sums[1]/count),"green_red":q(sums[2]/count),"blue_red":q(sums[5]/count),"edge":q(sums[3]/count),"spikes":q(sums[4]/count),"clipped":q(bad as f64/count),"crushed":q(deep as f64/count),"span":q(quant(0.9)-quant(0.1))})
}
fn main() {
    let args: Vec<_> = env::args().skip(1).collect();
    let input = &args[0];
    let s = &args[1];
    let rgb = image::open(input).unwrap().into_rgb8();
    let (w, h) = rgb.dimensions();
    if args.get(2).map(String::as_str) == Some("--panel") {
        // Uniform centre crop for sources with a different aspect ratio. No export metadata.
        let scale = (w / 8).min(h / 5);
        let (cw, ch) = (scale * 8, scale * 5);
        assert!(scale >= 200 && !std::path::Path::new(s).exists());
        let crop = crop_imm(&rgb, (w - cw) / 2, (h - ch) / 2, cw, ch).to_image();
        let sample = resize(&crop, 1600, 1000, FilterType::Lanczos3);
        let mut f = BufWriter::new(
            fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(s)
                .unwrap(),
        );
        JpegEncoder::new_with_quality(&mut f, 96)
            .encode_image(&sample)
            .unwrap();
        f.flush().unwrap();
        println!(
            "{}",
            json!({"size":[w,h],"crop":[(w-cw)/2,(h-ch)/2,cw,ch],"out":[1600,1000],"quality":96})
        );
        return;
    }
    let target = w.min(1600);
    let r: Value = fs::read("review.json")
        .ok()
        .map(|x| serde_json::from_slice(&x).unwrap())
        .unwrap_or(json!({}));
    let mut stats = json!({"frame":measure(&rgb,[0,0,w,h]),"width":w,"height":h});
    if let Some(map) = r["regions"].as_object() {
        for (k, b) in map {
            let xy = std::array::from_fn::<_, 4, _>(|i| {
                (b[i].as_f64().unwrap() * if i % 2 == 0 { w as f64 } else { h as f64 }).round()
                    as u32
            });
            assert!(xy[0] < xy[2] && xy[1] < xy[3] && xy[2] <= w && xy[3] <= h);
            stats[k] = measure(&rgb, [xy[0], xy[1], xy[2] - xy[0], xy[3] - xy[1]]);
        }
    }
    fs::write(
        format!("{s}-quality.json"),
        serde_json::to_vec_pretty(&stats).unwrap(),
    )
    .unwrap();
    save(
        &resize(&rgb, target, target * h / w, FilterType::Lanczos3),
        &format!("{s}-view.jpg"),
    );
    let (tw, th) = (w.min(720), h.min(420));
    let mut strip = RgbImage::new(2 * tw, 2 * th);
    let def = json!([[0.35, 0.5], [0.65, 0.5], [0.5, 0.75], [0.5, 0.25]]);
    let spots = r.get("spots").unwrap_or(&def);
    for i in 0..4 {
        let p = &spots[i];
        let x = ((p[0].as_f64().unwrap() * w as f64 - tw as f64 / 2.).round() as u32).min(w - tw);
        let y = ((p[1].as_f64().unwrap() * h as f64 - th as f64 / 2.).round() as u32).min(h - th);
        let piece = crop_imm(&rgb, x, y, tw, th).to_image();
        image::imageops::replace(
            &mut strip,
            &piece,
            ((i as u32 % 2) * tw) as i64,
            ((i as u32 / 2) * th) as i64,
        );
    }
    save(&strip, &format!("{s}-details.jpg"));
}
