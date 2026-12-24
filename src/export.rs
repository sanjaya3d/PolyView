//! Saves the open model's shape and colours. Textures are not written.

use std::io::Write;
use std::path::Path;

use crate::renderer::Vertex;

#[derive(Clone, Copy, PartialEq)]
pub enum Format {
    Glb,
    Obj,
    Stl,
}

impl Format {
    pub const ALL: [Format; 3] = [Format::Glb, Format::Obj, Format::Stl];

    pub fn label(self) -> &'static str {
        match self {
            Format::Glb => "GLB",
            Format::Obj => "OBJ",
            Format::Stl => "STL",
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            Format::Glb => "glb",
            Format::Obj => "obj",
            Format::Stl => "stl",
        }
    }
}

pub fn save(path: &Path, format: Format, vertices: &[Vertex]) -> std::io::Result<()> {
    let mut out = std::io::BufWriter::new(std::fs::File::create(path)?);
    match format {
        Format::Glb => glb(&mut out, vertices)?,
        Format::Obj => obj(&mut out, vertices)?,
        Format::Stl => stl(&mut out, vertices)?,
    }
    out.flush()
}

fn to_linear(c: f32) -> f32 {
    if c <= 0.040_45 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn glb(out: &mut impl Write, vertices: &[Vertex]) -> std::io::Result<()> {
    let mut min = [f32::MAX; 3];
    let mut max = [f32::MIN; 3];
    let mut data = Vec::with_capacity(vertices.len() * 36);
    for v in vertices {
        for a in 0..3 {
            min[a] = min[a].min(v.pos[a]);
            max[a] = max[a].max(v.pos[a]);
        }
        for f in v.pos.into_iter().chain(v.normal).chain(v.color.map(to_linear)) {
            data.extend(f.to_le_bytes());
        }
    }
    let n = vertices.len();
    let accessor = |offset: usize| {
        format!(r#""bufferView":0,"byteOffset":{offset},"componentType":5126,"count":{n},"type":"VEC3""#)
    };
    let mut json = format!(
        r#"{{"asset":{{"version":"2.0","generator":"Polyview"}},"scene":0,"scenes":[{{"nodes":[0]}}],"nodes":[{{"mesh":0}}],"meshes":[{{"primitives":[{{"attributes":{{"POSITION":0,"NORMAL":1,"COLOR_0":2}}}}]}}],"buffers":[{{"byteLength":{len}}}],"bufferViews":[{{"buffer":0,"byteLength":{len},"byteStride":36,"target":34962}}],"accessors":[{{{},"min":{min:?},"max":{max:?}}},{{{}}},{{{}}}]}}"#,
        accessor(0),
        accessor(12),
        accessor(24),
        len = data.len(),
    );
    while json.len() % 4 != 0 {
        json.push(' ');
    }
    out.write_all(b"glTF")?;
    for n in [2, 28 + json.len() + data.len(), json.len(), 0x4E4F_534A] {
        out.write_all(&(n as u32).to_le_bytes())?;
    }
    out.write_all(json.as_bytes())?;
    for n in [data.len(), 0x004E_4942] {
        out.write_all(&(n as u32).to_le_bytes())?;
    }
    out.write_all(&data)
}

fn obj(out: &mut impl Write, vertices: &[Vertex]) -> std::io::Result<()> {
    writeln!(out, "# Exported by Polyview")?;
    for v in vertices {
        let ([x, y, z], [a, b, c]) = (v.pos, v.normal);
        writeln!(out, "v {x} {y} {z}\nvn {a} {b} {c}")?;
    }
    for i in (1..=vertices.len()).step_by(3) {
        writeln!(out, "f {i}//{i} {0}//{0} {1}//{1}", i + 1, i + 2)?;
    }
    Ok(())
}

/// Binary STL, turned back to Z-up.
fn stl(out: &mut impl Write, vertices: &[Vertex]) -> std::io::Result<()> {
    let z_up = |[x, y, z]: [f32; 3]| [x, -z, y];
    out.write_all(&[0; 80])?;
    out.write_all(&((vertices.len() / 3) as u32).to_le_bytes())?;
    for t in vertices.chunks_exact(3) {
        let [a, b, c] = [0, 1, 2].map(|i| glam::Vec3::from(z_up(t[i].pos)));
        let normal = (b - a).cross(c - a).normalize_or_zero();
        for f in [normal, a, b, c].iter().flat_map(|v| v.to_array()) {
            out.write_all(&f.to_le_bytes())?;
        }
        out.write_all(&[0; 2])?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_format_can_be_opened_again() {
        let model = crate::samples::build(1);
        for format in Format::ALL {
            let path = std::env::temp_dir().join(format!(
                "mv-{}-out.{}",
                std::process::id(),
                format.extension()
            ));
            save(&path, format, &model.vertices).unwrap();
            let again = crate::loader::load(&path).unwrap();
            assert_eq!(again.triangles(), model.triangles(), "{}", format.label());
            assert!(again.min.abs_diff_eq(model.min, 1.0e-4), "{}", format.label());
            assert!(again.max.abs_diff_eq(model.max, 1.0e-4), "{}", format.label());
        }
    }
}
