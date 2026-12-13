//! The app icon, drawn in code: a dark tile with a row of bits over an accent "=". The window
//! icon is rendered at startup; `assets/calc.ico` (the exe icon on Windows) is written from
//! the same drawing by `cargo test -- --ignored write_ico`, so there's one source of truth.

const BG: [f32; 3] = [30.0, 32.0, 36.0];
const ACCENT: [f32; 3] = [90.0, 160.0, 255.0];
const OFF: [f32; 3] = [70.0, 74.0, 82.0];
/// Lit bits in the top row, left to right.
const BITS: [bool; 4] = [true, false, true, true];
/// Samples per pixel side, for smooth edges.
const SS: u32 = 4;

/// A rounded rectangle, in units of the icon size (0..1).
struct Shape {
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    r: f32,
    color: [f32; 3],
}

impl Shape {
    fn contains(&self, x: f32, y: f32) -> bool {
        if x < self.x0 || x > self.x1 || y < self.y0 || y > self.y1 {
            return false;
        }
        // Distance from the inner rectangle the corners are rounded around.
        let dx = (self.x0 + self.r - x).max(x - (self.x1 - self.r)).max(0.0);
        let dy = (self.y0 + self.r - y).max(y - (self.y1 - self.r)).max(0.0);
        dx * dx + dy * dy <= self.r * self.r
    }
}

fn shapes() -> Vec<Shape> {
    let rect = |x0, y0, x1, y1, r, color| Shape {
        x0,
        y0,
        x1,
        y1,
        r,
        color,
    };
    let mut s = vec![rect(0.04, 0.04, 0.96, 0.96, 0.2, BG)];
    let (bit, gap) = (0.12, 0.04);
    let left = 0.5 - (4.0 * bit + 3.0 * gap) / 2.0;
    for (i, &on) in BITS.iter().enumerate() {
        let x = left + i as f32 * (bit + gap);
        let color = if on { ACCENT } else { OFF };
        s.push(rect(x, 0.22, x + bit, 0.22 + bit, 0.025, color));
    }
    s.push(rect(0.24, 0.50, 0.76, 0.60, 0.04, ACCENT));
    s.push(rect(0.24, 0.68, 0.76, 0.78, 0.04, ACCENT));
    s
}

/// The icon as `size`×`size` RGBA, rows top to bottom.
pub fn rgba(size: u32) -> Vec<u8> {
    let shapes = shapes();
    let mut out = Vec::with_capacity((size * size * 4) as usize);
    let n = (SS * SS) as f32;
    for py in 0..size {
        for px in 0..size {
            let (mut rgb, mut cover) = ([0.0f32; 3], 0.0);
            for sy in 0..SS {
                for sx in 0..SS {
                    let x = (px as f32 + (sx as f32 + 0.5) / SS as f32) / size as f32;
                    let y = (py as f32 + (sy as f32 + 0.5) / SS as f32) / size as f32;
                    // Later shapes are drawn over earlier ones.
                    if let Some(s) = shapes.iter().rev().find(|s| s.contains(x, y)) {
                        for (sum, c) in rgb.iter_mut().zip(s.color) {
                            *sum += c;
                        }
                        cover += 1.0;
                    }
                }
            }
            if cover == 0.0 {
                out.extend([0, 0, 0, 0]);
            } else {
                // Straight (not premultiplied) alpha, as both egui and ICO expect.
                out.extend(rgb.map(|c| (c / cover).round() as u8));
                out.push((cover / n * 255.0).round() as u8);
            }
        }
    }
    out
}

pub fn window_icon() -> eframe::egui::IconData {
    const SIZE: u32 = 64;
    eframe::egui::IconData {
        rgba: rgba(SIZE),
        width: SIZE,
        height: SIZE,
    }
}

/// An .ico with one 32-bit BMP image per size (BMP rather than PNG: no compressor needed).
#[cfg(test)]
fn ico(sizes: &[u32]) -> Vec<u8> {
    let images: Vec<Vec<u8>> = sizes.iter().map(|&s| bmp(s)).collect();
    let mut out = Vec::new();
    out.extend(0u16.to_le_bytes()); // reserved
    out.extend(1u16.to_le_bytes()); // type: icon
    out.extend((sizes.len() as u16).to_le_bytes());
    let mut offset = 6 + 16 * sizes.len() as u32;
    for (&s, img) in sizes.iter().zip(&images) {
        // 0 in the one-byte width/height fields means 256.
        out.extend([s as u8, s as u8, 0, 0]);
        out.extend(1u16.to_le_bytes()); // colour planes
        out.extend(32u16.to_le_bytes()); // bits per pixel
        out.extend((img.len() as u32).to_le_bytes());
        out.extend(offset.to_le_bytes());
        offset += img.len() as u32;
    }
    for img in images {
        out.extend(img);
    }
    out
}

/// BITMAPINFOHEADER + BGRA pixels bottom-up + the 1-bit AND mask (all zero: alpha decides).
#[cfg(test)]
fn bmp(size: u32) -> Vec<u8> {
    let px = rgba(size);
    let mut out = Vec::new();
    out.extend(40u32.to_le_bytes());
    out.extend((size as i32).to_le_bytes());
    out.extend((2 * size as i32).to_le_bytes()); // XOR image + AND mask
    out.extend(1u16.to_le_bytes());
    out.extend(32u16.to_le_bytes());
    out.extend([0u8; 24]); // no compression, sizes and palette unused
    for row in (0..size).rev() {
        for col in 0..size {
            let i = ((row * size + col) * 4) as usize;
            out.extend([px[i + 2], px[i + 1], px[i], px[i + 3]]);
        }
    }
    let mask_row = size.div_ceil(32) * 4;
    out.extend(vec![0u8; (mask_row * size) as usize]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn corners_are_transparent_and_centre_is_drawn() {
        let px = rgba(32);
        assert_eq!(px.len(), 32 * 32 * 4);
        assert_eq!(px[3], 0, "top-left corner is outside the rounded tile");
        let centre = ((16 * 32 + 16) * 4) as usize;
        assert_eq!(px[centre + 3], 255);
    }

    #[test]
    fn ico_layout() {
        let ico = ico(&[16, 32]);
        assert_eq!(&ico[..6], &[0, 0, 1, 0, 2, 0]);
        let size16 = 40 + 16 * 16 * 4 + 4 * 16;
        assert_eq!(ico.len(), 6 + 2 * 16 + size16 + (40 + 32 * 32 * 4 + 4 * 32));
    }

    /// Regenerates the exe icon after a change to the drawing.
    #[test]
    #[ignore]
    fn write_ico() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/assets/calc.ico");
        std::fs::write(path, ico(&[16, 20, 24, 32, 40, 48, 64, 256])).unwrap();
    }
}
