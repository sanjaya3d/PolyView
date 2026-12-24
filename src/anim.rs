//! Node animation, skinning and shape keys, worked out on the CPU.

use glam::{Mat3, Mat4, Quat, Vec3};

use crate::renderer::Vertex;

#[derive(Clone, Copy)]
pub struct Node {
    pub parent: Option<usize>,
    pub translation: Vec3,
    pub rotation: Quat,
    pub scale: Vec3,
}

/// A matrix that vertices follow: a node, plus an offset applied first.
pub struct Slot {
    pub node: usize,
    pub offset: Mat4,
}

/// Which slots move one vertex, and its shape key offsets.
#[derive(Clone, Copy)]
pub struct Binding {
    pub slots: [u32; 4],
    pub weights: [f32; 4],
    pub morph_node: u32,
    pub delta_start: u32,
    pub delta_count: u32,
}

impl Binding {
    pub fn rigid(slot: u32) -> Self {
        Self {
            slots: [slot, 0, 0, 0],
            weights: [1.0, 0.0, 0.0, 0.0],
            morph_node: 0,
            delta_start: 0,
            delta_count: 0,
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Property {
    Translation,
    Rotation,
    Scale,
    Weights,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Curve {
    Step,
    Linear,
    Cubic,
}

pub struct Track {
    pub node: usize,
    pub property: Property,
    pub curve: Curve,
    pub times: Vec<f32>,
    /// All keys one after another. Cubic keys hold in-tangent, value, out-tangent.
    pub values: Vec<f32>,
}

impl Track {
    /// Value at `time`, `width` numbers long.
    fn sample(&self, time: f32) -> Option<Vec<f32>> {
        let keys = self.times.len();
        let per_key = if self.curve == Curve::Cubic { 3 } else { 1 };
        if keys == 0 || self.values.len() % (keys * per_key) != 0 {
            return None;
        }
        let width = self.values.len() / (keys * per_key);
        let part = |key: usize, which: usize| {
            let start = (key * per_key + which) * width;
            &self.values[start..start + width]
        };
        let value = |key: usize| part(key, per_key / 2);

        let next = self.times.partition_point(|&t| t <= time);
        if next == 0 {
            return Some(value(0).to_vec());
        }
        if next == keys || self.curve == Curve::Step {
            return Some(value(next - 1).to_vec());
        }
        let (a, b) = (next - 1, next);
        let span = self.times[b] - self.times[a];
        let t = (time - self.times[a]) / span.max(1.0e-6);
        if self.curve == Curve::Cubic {
            let (t2, t3) = (t * t, t * t * t);
            return Some(
                (0..width)
                    .map(|i| {
                        (2.0 * t3 - 3.0 * t2 + 1.0) * value(a)[i]
                            + (t3 - 2.0 * t2 + t) * span * part(a, 2)[i]
                            + (-2.0 * t3 + 3.0 * t2) * value(b)[i]
                            + (t3 - t2) * span * part(b, 0)[i]
                    })
                    .collect(),
            );
        }
        if self.property == Property::Rotation && width == 4 {
            let q = Quat::from_slice(value(a)).slerp(Quat::from_slice(value(b)), t);
            return Some(q.to_array().to_vec());
        }
        Some((0..width).map(|i| value(a)[i] + (value(b)[i] - value(a)[i]) * t).collect())
    }
}

pub enum Motion {
    /// glTF: keyframes on each node.
    Tracks(Vec<Track>),
    /// FBX: every node's world matrix, sampled at a fixed rate.
    Frames { rate: f32, frames: Vec<Vec<Mat4>> },
}

pub struct Clip {
    pub name: String,
    pub duration: f32,
    pub motion: Motion,
}

#[derive(Default)]
pub struct Rig {
    pub nodes: Vec<Node>,
    pub slots: Vec<Slot>,
    /// Node world matrices of the rest pose.
    pub rest: Vec<Mat4>,
    pub rest_weights: Vec<Vec<f32>>,
    pub clips: Vec<Clip>,
    /// Vertices in mesh space, with one binding each.
    pub local: Vec<Vertex>,
    pub bindings: Vec<Binding>,
    pub deltas: Vec<Vec3>,
}

/// World matrices from parent links. Loops in a damaged file are cut off.
pub fn world_matrices(nodes: &[Node]) -> Vec<Mat4> {
    let mut children = vec![Vec::new(); nodes.len()];
    let mut stack = Vec::new();
    for (i, node) in nodes.iter().enumerate() {
        match node.parent {
            Some(p) if p < nodes.len() => children[p].push(i),
            _ => stack.push((i, Mat4::IDENTITY)),
        }
    }
    let mut out = vec![Mat4::IDENTITY; nodes.len()];
    while let Some((i, parent)) = stack.pop() {
        let n = &nodes[i];
        out[i] = parent * Mat4::from_scale_rotation_translation(n.scale, n.rotation, n.translation);
        let world = out[i];
        stack.extend(children[i].iter().map(|&c| (c, world)));
    }
    out
}

impl Rig {
    /// Vertices at `time` of a clip, or in the rest pose.
    pub fn pose(&self, clip: Option<usize>, time: f32) -> Vec<Vertex> {
        let mut weights = self.rest_weights.clone();
        let world = match clip.and_then(|c| self.clips.get(c)).map(|c| &c.motion) {
            Some(Motion::Tracks(tracks)) => {
                let mut nodes = self.nodes.clone();
                for track in tracks {
                    let Some(v) = track.sample(time) else { continue };
                    let Some(node) = nodes.get_mut(track.node) else { continue };
                    match track.property {
                        Property::Translation if v.len() == 3 => node.translation = Vec3::from_slice(&v),
                        Property::Scale if v.len() == 3 => node.scale = Vec3::from_slice(&v),
                        Property::Rotation if v.len() == 4 => {
                            node.rotation = Quat::from_slice(&v).normalize();
                        }
                        Property::Weights => weights[track.node] = v,
                        _ => {}
                    }
                }
                world_matrices(&nodes)
            }
            Some(Motion::Frames { rate, frames }) => {
                let index = (time * rate).round().max(0.0) as usize;
                frames
                    .get(index.min(frames.len().saturating_sub(1)))
                    .unwrap_or(&self.rest)
                    .clone()
            }
            None => self.rest.clone(),
        };

        let matrices: Vec<(Mat4, Mat3)> = self
            .slots
            .iter()
            .map(|s| {
                let m = world[s.node] * s.offset;
                (m, Mat3::from_mat4(m).inverse().transpose())
            })
            .collect();

        self.local
            .iter()
            .zip(&self.bindings)
            .map(|(v, b)| {
                let mut pos = Vec3::from(v.pos);
                if b.delta_count > 0 {
                    let w = &weights[b.morph_node as usize];
                    let deltas = &self.deltas[b.delta_start as usize..][..b.delta_count as usize];
                    for (d, w) in deltas.iter().zip(w) {
                        pos += *d * *w;
                    }
                }
                let normal = Vec3::from(v.normal);
                let (mut p, mut n, mut total) = (Vec3::ZERO, Vec3::ZERO, 0.0);
                for (&slot, &weight) in b.slots.iter().zip(&b.weights) {
                    if weight > 0.0 {
                        let (m, nm) = matrices[slot as usize];
                        p += m.transform_point3(pos) * weight;
                        n += nm * normal * weight;
                        total += weight;
                    }
                }
                Vertex {
                    pos: (p / total.max(1.0e-6)).to_array(),
                    normal: n.normalize_or(normal).to_array(),
                    ..*v
                }
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(property: Property, curve: Curve, values: Vec<f32>) -> Track {
        Track { node: 0, property, curve, times: vec![0.0, 2.0], values }
    }

    #[test]
    fn keys_are_blended_and_held_at_the_ends() {
        let t = track(Property::Translation, Curve::Linear, vec![0., 0., 0., 4., 0., 0.]);
        assert_eq!(t.sample(1.0).unwrap(), [2., 0., 0.]);
        assert_eq!(t.sample(-1.0).unwrap(), [0., 0., 0.]);
        assert_eq!(t.sample(9.0).unwrap(), [4., 0., 0.]);
        let s = track(Property::Weights, Curve::Step, vec![0.0, 1.0]);
        assert_eq!(s.sample(1.9).unwrap(), [0.0]);
    }

    #[test]
    fn a_vertex_between_two_bones_moves_half_way() {
        let node = Node { parent: None, translation: Vec3::ZERO, rotation: Quat::IDENTITY, scale: Vec3::ONE };
        let mut moving = track(Property::Translation, Curve::Linear, vec![0., 0., 0., 4., 0., 0.]);
        moving.node = 1;
        let rig = Rig {
            nodes: vec![node; 2],
            slots: (0..2).map(|node| Slot { node, offset: Mat4::IDENTITY }).collect(),
            rest: vec![Mat4::IDENTITY; 2],
            rest_weights: vec![Vec::new(); 2],
            clips: vec![Clip { name: "a".into(), duration: 2.0, motion: Motion::Tracks(vec![moving]) }],
            local: vec![Vertex { pos: [1.0, 0.0, 0.0], normal: [0.0, 1.0, 0.0], color: [1.0; 3], uv: [0.0; 2] }],
            bindings: vec![Binding { slots: [0, 1, 0, 0], weights: [0.5, 0.5, 0.0, 0.0], ..Binding::rigid(0) }],
            deltas: Vec::new(),
        };
        assert_eq!(rig.pose(Some(0), 2.0)[0].pos, [3.0, 0.0, 0.0]);
        assert_eq!(rig.pose(None, 0.0)[0].pos, [1.0, 0.0, 0.0]);
    }
}
