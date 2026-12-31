//! A compact, dependency-free proof board. Panels share exactly the same framing.
use super::*;
use image::{Rgb, RgbImage};

const PAPER: [u8; 3] = [225, 232, 236];
const CYAN: [u8; 3] = [56, 190, 246];
const CORAL: [u8; 3] = [249, 105, 81];
const MINT: [u8; 3] = [103, 229, 186];
const MUTED: [u8; 3] = [144, 166, 185];

fn glyph(c: char) -> [u8; 5] {
    match c {
        '0' => [7, 5, 5, 5, 7],
        '1' => [2, 6, 2, 2, 7],
        '2' => [7, 1, 7, 4, 7],
        '3' => [7, 1, 7, 1, 7],
        '4' => [5, 5, 7, 1, 1],
        '5' => [7, 4, 7, 1, 7],
        '6' => [7, 4, 7, 5, 7],
        '7' => [7, 1, 1, 1, 1],
        '8' => [7, 5, 7, 5, 7],
        '9' => [7, 5, 7, 1, 7],
        '.' => [0, 0, 0, 0, 2],
        '%' => [5, 1, 2, 4, 5],
        'A' => [2, 5, 7, 5, 5],
        'B' => [6, 5, 6, 5, 6],
        'C' => [7, 4, 4, 4, 7],
        'D' => [6, 5, 5, 5, 6],
        'E' => [7, 4, 6, 4, 7],
        'F' => [7, 4, 6, 4, 4],
        'G' => [7, 4, 5, 5, 7],
        'H' => [5, 5, 7, 5, 5],
        'I' => [7, 2, 2, 2, 7],
        'M' => [5, 7, 7, 5, 5],
        'N' => [5, 7, 7, 7, 5],
        'O' => [7, 5, 5, 5, 7],
        'R' => [6, 5, 6, 5, 5],
        'S' => [7, 4, 7, 1, 7],
        'T' => [7, 2, 2, 2, 2],
        'U' => [5, 5, 5, 5, 7],
        'X' => [5, 5, 2, 5, 5],
        _ => [0; 5],
    }
}
fn label(img: &mut RgbImage, x: u32, y: u32, s: u32, text: &str, c: [u8; 3]) {
    for (i, ch) in text.chars().enumerate() {
        for (j, row) in glyph(ch).into_iter().enumerate() {
            for k in 0..3 {
                if row & (4 >> k) == 0 {
                    continue;
                }
                for dy in 0..s {
                    for dx in 0..s {
                        img.put_pixel(
                            x + (4 * i as u32 + k) * s + dx,
                            y + j as u32 * s + dy,
                            Rgb(c),
                        );
                    }
                }
            }
        }
    }
}

pub(super) fn save(
    path: &Path,
    view: &View,
    before: &[u8],
    after: &[u8],
    scores: [f64; 2],
) -> Result<()> {
    let scale = (320. / view.w as f64)
        .clamp(1., 8.)
        .min(2048. / view.w.max(view.h) as f64);
    let w = (view.w as f64 * scale).round().max(1.) as u32;
    let h = (view.h as f64 * scale).round().max(1.) as u32;
    let panel = w.max(160);
    let s = (panel / 110).clamp(2, 6);
    let margin = 5 * s;
    let top = 15 * s;
    let bottom = 13 * s;
    let mut out = RgbImage::from_pixel(3 * panel + 4 * margin, h + top + bottom, Rgb([12, 18, 26]));
    for (i, mask) in [&view.target[..], before, after].into_iter().enumerate() {
        let left = margin + i as u32 * (panel + margin);
        let accent = [PAPER, MUTED, MINT][i];
        label(
            &mut out,
            left,
            margin,
            s,
            ["REFERENCE", "BEFORE", "AFTER"][i],
            accent,
        );
        if i > 0 {
            let text = format!("{:.2}%", scores[i - 1] * 100.);
            label(
                &mut out,
                left + panel - 4 * s * text.len() as u32,
                margin,
                s,
                &text,
                accent,
            );
        }
        for y in 0..h {
            for x in 0..w {
                let src =
                    (y as usize * view.h / h as usize) * view.w + x as usize * view.w / w as usize;
                let color = match (view.target[src], mask[src]) {
                    (1, 1) => PAPER,
                    (1, 0) => CYAN,
                    (0, 1) => CORAL,
                    _ => [25, 34, 45],
                };
                out.put_pixel(left + (panel - w) / 2 + x, top + y, Rgb(color));
            }
        }
    }
    for (i, (name, c)) in [("MATCH", PAPER), ("MISSING", CYAN), ("EXCESS", CORAL)]
        .into_iter()
        .enumerate()
    {
        label(
            &mut out,
            margin + i as u32 * 44 * s,
            h + top + margin,
            s,
            name,
            c,
        );
    }
    let file = fs::File::create_new(path).map_err(error)?;
    let mut writer = std::io::BufWriter::new(file);
    out.write_to(&mut writer, image::ImageOutputFormat::Png)
        .map_err(error)?;
    std::io::Write::flush(&mut writer).map_err(error)
}
