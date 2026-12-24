//! Draws a model on the CPU, for File Explorer thumbnails.
//! No window or graphics card is needed.

use std::io::Write;
use std::path::Path;

use glam::{Vec3, Vec4};

use crate::camera::Camera;
use crate::loader::{self, Model};

/// A square picture with a clear background.
pub fn draw(model: &Model, size: u32) -> image::RgbaImage {
    // Drawn at twice the size and shrunk, which smooths the edges.
    let n = (size * 2) as usize;
    let mut camera = Camera::default();
    camera.frame(model.min, model.max, 1.0);
    // Tighter than the viewport, so small thumbnails stay readable.
    camera.distance *= 0.8;
    let view_proj = camera.view_proj(1.0);
    let eye = camera.eye();
    let light = Vec3::new(0.5, 0.8, 0.6).normalize();

    let mut pixels = image::RgbaImage::new(n as u32, n as u32);
    let mut depth = vec![f32::MAX; n * n];

    for part in &model.parts {
        let texture = part.image.and_then(|i| model.images.get(i));
        let range = part.start as usize..(part.start + part.count) as usize;
        for tri in model.vertices[range].chunks_exact(3) {
            let clip: [Vec4; 3] =
                [0, 1, 2].map(|i| view_proj * Vec3::from(tri[i].pos).extend(1.0));
            if clip.iter().any(|c| c.w <= 0.0) {
                continue;
            }
            let screen = clip.map(|c| {
                Vec3::new(
                    (c.x / c.w + 1.0) * 0.5 * n as f32,
                    (1.0 - c.y / c.w) * 0.5 * n as f32,
                    c.z / c.w,
                )
            });
            let edge = |a: Vec3, b: Vec3, x: f32, y: f32| (b.x - a.x) * (y - a.y) - (b.y - a.y) * (x - a.x);
            let area = edge(screen[0], screen[1], screen[2].x, screen[2].y);
            if area.abs() < 1.0e-6 {
                continue;
            }
            let low = screen[0].min(screen[1]).min(screen[2]).max(Vec3::ZERO);
            let high = screen[0].max(screen[1]).max(screen[2]);
            for y in low.y as usize..(high.y.ceil().max(0.0) as usize).min(n) {
                for x in low.x as usize..(high.x.ceil().max(0.0) as usize).min(n) {
                    let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                    let w = [
                        edge(screen[1], screen[2], px, py) / area,
                        edge(screen[2], screen[0], px, py) / area,
                        edge(screen[0], screen[1], px, py) / area,
                    ];
                    if w.iter().any(|&w| w < 0.0) {
                        continue;
                    }
                    let z = w[0] * screen[0].z + w[1] * screen[1].z + w[2] * screen[2].z;
                    if z >= depth[y * n + x] {
                        continue;
                    }
                    // Weights corrected for perspective.
                    let mut p = [0, 1, 2].map(|i| w[i] / clip[i].w);
                    let sum: f32 = p.iter().sum();
                    p = p.map(|v| v / sum);

                    let mix = |f: &dyn Fn(usize) -> Vec3| f(0) * p[0] + f(1) * p[1] + f(2) * p[2];
                    let mut color = mix(&|i| Vec3::from(tri[i].color));
                    if let Some(image) = texture {
                        let uv = mix(&|i| Vec3::new(tri[i].uv[0], tri[i].uv[1], 0.0));
                        let at = |v: f32, len: u32| ((v.rem_euclid(1.0) * len as f32) as u32).min(len - 1);
                        let t = image.get_pixel(at(uv.x, image.width()), at(uv.y, image.height())).0;
                        if t[3] < 26 {
                            continue;
                        }
                        color *= Vec3::new(f32::from(t[0]), f32::from(t[1]), f32::from(t[2])) / 255.0;
                    }
                    let to_eye = (eye - mix(&|i| Vec3::from(tri[i].pos))).normalize_or_zero();
                    let mut normal = mix(&|i| Vec3::from(tri[i].normal)).normalize_or_zero();
                    if normal.dot(to_eye) < 0.0 {
                        normal = -normal;
                    }
                    let lit = 0.25 + 0.58 * normal.dot(light).max(0.0) + 0.22 * normal.dot(to_eye).max(0.0);
                    let c = (color * lit * 255.0).clamp(Vec3::ZERO, Vec3::splat(255.0));
                    depth[y * n + x] = z;
                    pixels.put_pixel(x as u32, y as u32, image::Rgba([c.x as u8, c.y as u8, c.z as u8, 255]));
                }
            }
        }
    }

    // Average each 2 x 2 block, keeping colour multiplied by alpha while adding.
    image::RgbaImage::from_fn(size, size, |x, y| {
        let mut sum = [0u32; 3];
        let mut covered = 0;
        for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
            let p = pixels.get_pixel(x * 2 + dx, y * 2 + dy).0;
            if p[3] > 0 {
                covered += 1;
                for i in 0..3 {
                    sum[i] += u32::from(p[i]);
                }
            }
        }
        let c = sum.map(|s| (s / covered.max(1)) as u8);
        image::Rgba([c[0], c[1], c[2], (covered * 255 / 4) as u8])
    })
}

/// Writes "PVTH", width, height, then BGRA pixels with premultiplied alpha,
/// which is the layout Windows wants for thumbnails.
pub fn write(input: &Path, output: &Path, size: u32) -> Result<(), String> {
    let model = loader::load(input)?;
    let picture = draw(&model, size.clamp(16, 1024));
    let mut data = b"PVTH".to_vec();
    data.extend(picture.width().to_le_bytes());
    data.extend(picture.height().to_le_bytes());
    for p in picture.pixels() {
        let [r, g, b, a] = p.0.map(u32::from);
        data.extend([b * a / 255, g * a / 255, r * a / 255, a].map(|v| v as u8));
    }
    std::fs::File::create(output)
        .and_then(|mut f| f.write_all(&data))
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn model_is_centred_on_a_clear_background() {
        let picture = draw(&crate::samples::build(0), 128);
        assert_eq!(picture.get_pixel(0, 0).0[3], 0);
        assert_eq!(picture.get_pixel(64, 64).0[3], 255);
    }
}
