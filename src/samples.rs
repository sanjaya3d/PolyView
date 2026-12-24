//! The three built-in test shapes.

use glam::Vec3;

use crate::loader::{Builder, Model};

pub const NAMES: [&str; 3] = ["Test Cube", "Chamfer", "Octahedron"];

pub fn build(index: usize) -> Model {
    let (points, faces): (Vec<[f32; 3]>, Vec<Vec<usize>>) = match index {
        1 => {
            let (s, b) = (0.72, 1.05);
            let ring = [[-s, -b], [s, -b], [b, -s], [b, s], [s, b], [-s, b], [-b, s], [-b, -s]];
            let points = [-s, s]
                .iter()
                .flat_map(|&z| ring.iter().map(move |p| [p[0], p[1], z]))
                .collect();
            let mut faces: Vec<Vec<usize>> = vec![(0..8).collect(), (8..16).collect()];
            faces.extend((0..8).map(|i| vec![i, (i + 1) % 8, (i + 1) % 8 + 8, i + 8]));
            (points, faces)
        }
        2 => {
            let r = 1.35;
            (
                vec![[0., r, 0.], [r, 0., 0.], [0., 0., r], [-r, 0., 0.], [0., 0., -r], [0., -r, 0.]],
                [[0, 2, 1], [0, 1, 4], [0, 4, 3], [0, 3, 2], [5, 1, 2], [5, 4, 1], [5, 3, 4], [5, 2, 3]]
                    .iter()
                    .map(|f| f.to_vec())
                    .collect(),
            )
        }
        _ => (
            (0..8)
                .map(|i| [0, 1, 2].map(|a| if i >> a & 1 == 0 { -1.0 } else { 1.0 }))
                .collect(),
            [[0, 2, 3, 1], [4, 5, 7, 6], [0, 1, 5, 4], [2, 6, 7, 3], [0, 4, 6, 2], [1, 3, 7, 5]]
                .iter()
                .map(|f| f.to_vec())
                .collect(),
        ),
    };

    let mut builder = Builder::default();
    for face in faces {
        for k in 1..face.len() - 1 {
            let mut tri = [face[0], face[k], face[k + 1]].map(|i| Vec3::from(points[i]));
            // All shapes are convex around the origin, so this points them outwards.
            if (tri[1] - tri[0]).cross(tri[2] - tri[0]).dot(tri[0]) < 0.0 {
                tri.swap(1, 2);
            }
            builder
                .triangle(tri, None, None, [0.72; 3])
                .expect("samples are tiny");
        }
    }
    builder
        .finish(NAMES[index.min(2)].to_owned(), "SAMPLE")
        .expect("samples have triangles")
}
