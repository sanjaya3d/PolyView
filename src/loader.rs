//! Reads model files into triangle lists, grouped by texture.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use glam::{Mat4, Vec3};
use image::RgbaImage;

use crate::anim::{self, Binding, Clip, Curve, Motion, Property, Rig, Slot, Track};
use crate::renderer::Vertex;

const GREY: [f32; 3] = [0.72; 3];
const WHITE: [f32; 3] = [1.0; 3];
/// Keeps the vertex buffer within what ordinary GPUs accept.
const MAX_VERTICES: usize = 5_700_000;
const MAX_TEXTURE: u32 = 4096;
const MAX_DELTAS: usize = 20_000_000;
const FBX_RATE: f32 = 30.0;
/// Most node matrices kept for FBX animation (about 190 MB).
const MAX_BAKED: usize = 3_000_000;

/// A run of vertices drawn with one texture.
pub struct Part {
    pub start: u32,
    pub count: u32,
    pub image: Option<usize>,
}

pub struct Model {
    pub name: String,
    pub format: &'static str,
    /// Three vertices per triangle. The app empties this once the card has a copy.
    pub vertices: Vec<Vertex>,
    pub parts: Vec<Part>,
    pub triangles: usize,
    pub images: Vec<RgbaImage>,
    pub points: usize,
    pub missing_textures: usize,
    pub min: Vec3,
    pub max: Vec3,
    /// Present only when the file has animation.
    pub rig: Option<Rig>,
}

impl Model {
    pub fn triangles(&self) -> usize {
        self.triangles
    }
}

#[derive(Default)]
pub struct Builder {
    vertices: Vec<Vertex>,
    parts: Vec<Part>,
    images: Vec<RgbaImage>,
    cache: HashMap<String, Option<usize>>,
    current: Option<usize>,
    missing: usize,
    rig: Rig,
    /// Bindings for the next triangle, in files with a node tree.
    pending: Option<[Binding; 3]>,
}

impl Builder {
    /// Use a texture for the triangles that follow. `read` runs once per key.
    fn texture(&mut self, key: Option<String>, read: impl FnOnce() -> Option<RgbaImage>) -> bool {
        self.current = key.and_then(|key| {
            if let Some(&known) = self.cache.get(&key) {
                return known;
            }
            let index = read().map(|mut image| {
                let (w, h) = image.dimensions();
                if w.max(h) > MAX_TEXTURE {
                    let k = MAX_TEXTURE as f32 / w.max(h) as f32;
                    let size = |v: u32| ((v as f32 * k) as u32).max(1);
                    image = image::imageops::thumbnail(&image, size(w), size(h));
                }
                self.images.push(image);
                self.images.len() - 1
            });
            if index.is_none() {
                self.missing += 1;
            }
            self.cache.insert(key, index);
            index
        });
        self.current.is_some()
    }

    /// Adds one triangle, working out a flat normal where the file has none.
    /// Triangles with broken numbers are skipped.
    pub fn triangle(
        &mut self,
        pos: [Vec3; 3],
        normals: Option<[Vec3; 3]>,
        uvs: Option<[[f32; 2]; 3]>,
        color: [f32; 3],
    ) -> Result<(), String> {
        let bindings = self.pending.take();
        if !pos.iter().all(|p| p.is_finite()) {
            return Ok(());
        }
        if self.vertices.len() + 3 > MAX_VERTICES {
            return Err("This model is too large to show (over 1.9 million triangles).".into());
        }
        let start = self.vertices.len() as u32;
        match self.parts.last_mut() {
            Some(part) if part.image == self.current => part.count += 3,
            _ => self.parts.push(Part { start, count: 3, image: self.current }),
        }
        self.rig.bindings.extend(bindings.into_iter().flatten());
        let flat = (pos[1] - pos[0]).cross(pos[2] - pos[0]).normalize_or(Vec3::Y);
        for i in 0..3 {
            let normal = normals
                .map(|n| n[i].normalize_or(flat))
                .filter(|n| n.is_finite())
                .unwrap_or(flat);
            self.vertices.push(Vertex {
                pos: pos[i].to_array(),
                normal: normal.to_array(),
                color,
                uv: uvs.map_or([0.0; 2], |uv| uv[i]),
            });
        }
        Ok(())
    }

    pub fn finish(mut self, name: String, format: &'static str) -> Result<Model, String> {
        if self.vertices.is_empty() {
            return Err("The file has no triangles to show.".into());
        }
        // Files with a node tree hold mesh-space vertices. Put them in the rest pose.
        let mut rig = None;
        if !self.rig.bindings.is_empty() {
            self.rig.local = std::mem::take(&mut self.vertices);
            self.vertices = self.rig.pose(None, 0.0);
            if !self.rig.clips.is_empty() {
                rig = Some(self.rig);
            }
        }
        let mut min = Vec3::splat(f32::MAX);
        let mut max = Vec3::splat(f32::MIN);
        let mut points = HashSet::new();
        for v in &self.vertices {
            min = min.min(Vec3::from(v.pos));
            max = max.max(Vec3::from(v.pos));
            points.insert(v.pos.map(f32::to_bits));
        }
        // Give back the spare room left over from growing these lists.
        self.vertices.shrink_to_fit();
        if let Some(rig) = &mut rig {
            rig.local.shrink_to_fit();
            rig.bindings.shrink_to_fit();
            rig.deltas.shrink_to_fit();
        }
        Ok(Model {
            triangles: self.vertices.len() / 3,
            name,
            format,
            points: points.len(),
            vertices: self.vertices,
            parts: self.parts,
            images: self.images,
            missing_textures: self.missing,
            min,
            max,
            rig,
        })
    }
}

pub fn load(path: &Path) -> Result<Model, String> {
    let extension = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    let mut out = Builder::default();
    let format = match extension.as_str() {
        "glb" => load_gltf(path, &mut out).map(|_| "GLB")?,
        "gltf" => load_gltf(path, &mut out).map(|_| "GLTF")?,
        "obj" => load_obj(path, &mut out).map(|_| "OBJ")?,
        "stl" => load_stl(path, &mut out).map(|_| "STL")?,
        "fbx" => load_fbx(path, &mut out).map(|_| "FBX")?,
        _ => return Err("This file type is not supported. Use GLB, glTF, OBJ, STL or FBX.".into()),
    };
    let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    out.finish(name, format)
}

fn to_srgb(linear: f32) -> f32 {
    let c = linear.clamp(0.0, 1.0);
    if c <= 0.003_130_8 {
        c * 12.92
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    }
}

fn decode(bytes: &[u8]) -> Option<RgbaImage> {
    image::load_from_memory(bytes).ok().map(|i| i.into_rgba8())
}

fn read_image(path: &Path) -> Option<RgbaImage> {
    image::open(path).ok().map(|i| i.into_rgba8())
}

fn gltf_image(data: gltf::image::Data) -> Option<RgbaImage> {
    use gltf::image::Format;
    let channels = match data.format {
        Format::R8 => 1,
        Format::R8G8 => 2,
        Format::R8G8B8 => 3,
        Format::R8G8B8A8 => 4,
        _ => return None,
    };
    let pixels = data
        .pixels
        .chunks_exact(channels)
        .flat_map(|p| match *p {
            [g] => [g, g, g, 255],
            [g, a] => [g, g, g, a],
            [r, g, b] => [r, g, b, 255],
            [r, g, b, a, ..] => [r, g, b, a],
            [] => [0; 4],
        })
        .collect();
    RgbaImage::from_raw(data.width, data.height, pixels)
}

fn load_gltf(path: &Path, out: &mut Builder) -> Result<(), String> {
    let fail = |e: gltf::Error| format!("Could not read the glTF file: {e}");
    let gltf::Gltf { document, blob } = gltf::Gltf::open(path).map_err(fail)?;
    // Images are read one by one below, so a missing texture cannot stop loading.
    let buffers = gltf::import_buffers(&document, path.parent(), blob).map_err(fail)?;

    let scene = document
        .default_scene()
        .or_else(|| document.scenes().next())
        .ok_or("The file has no scene.")?;

    let mut nodes: Vec<anim::Node> = document
        .nodes()
        .map(|n| {
            let (t, r, sc) = n.transform().decomposed();
            anim::Node {
                parent: None,
                translation: t.into(),
                rotation: glam::Quat::from_array(r),
                scale: sc.into(),
            }
        })
        .collect();
    for node in document.nodes() {
        for child in node.children() {
            nodes[child.index()].parent = Some(node.index());
        }
    }
    out.rig.rest = anim::world_matrices(&nodes);
    out.rig.rest_weights = document
        .nodes()
        .map(|n| {
            let weights = n.weights().or_else(|| n.mesh().and_then(|m| m.weights()));
            let targets = n
                .mesh()
                .and_then(|m| m.primitives().map(|p| p.morph_targets().count()).max())
                .unwrap_or(0);
            let mut w = weights.map_or_else(Vec::new, <[f32]>::to_vec);
            w.resize(targets, 0.0);
            w
        })
        .collect();
    out.rig.nodes = nodes;

    for animation in document.animations() {
        let mut tracks = Vec::new();
        let mut duration = 0.0f32;
        for channel in animation.channels() {
            use gltf::animation::util::ReadOutputs;
            use gltf::animation::Interpolation;
            let reader = channel.reader(|b| buffers.get(b.index()).map(|d| d.0.as_slice()));
            let (Some(inputs), Some(outputs)) = (reader.read_inputs(), reader.read_outputs()) else {
                continue;
            };
            let times: Vec<f32> = inputs.collect();
            duration = times.iter().copied().fold(duration, f32::max);
            let (property, values) = match outputs {
                ReadOutputs::Translations(v) => (Property::Translation, v.flatten().collect()),
                ReadOutputs::Rotations(v) => (Property::Rotation, v.into_f32().flatten().collect()),
                ReadOutputs::Scales(v) => (Property::Scale, v.flatten().collect()),
                ReadOutputs::MorphTargetWeights(v) => (Property::Weights, v.into_f32().collect()),
            };
            let curve = match channel.sampler().interpolation() {
                Interpolation::Step => Curve::Step,
                Interpolation::Linear => Curve::Linear,
                Interpolation::CubicSpline => Curve::Cubic,
            };
            tracks.push(Track { node: channel.target().node().index(), property, curve, times, values });
        }
        let name = animation
            .name()
            .map_or_else(|| format!("Clip {}", out.rig.clips.len() + 1), str::to_owned);
        if duration.is_finite() && !tracks.is_empty() {
            out.rig.clips.push(Clip { name, duration, motion: Motion::Tracks(tracks) });
        }
    }

    let mut stack: Vec<(gltf::Node, usize)> = scene.nodes().map(|n| (n, 0)).collect();
    while let Some((node, depth)) = stack.pop() {
        if depth > 256 {
            return Err("The file's object tree is too deep or loops back on itself.".into());
        }
        stack.extend(node.children().map(|c| (c, depth + 1)));

        let Some(mesh) = node.mesh() else { continue };
        // One slot for the node itself, then one for every bone of its skin.
        let own = out.rig.slots.len() as u32;
        out.rig.slots.push(Slot { node: node.index(), offset: Mat4::IDENTITY });
        let mut bones = 0;
        if let Some(skin) = node.skin() {
            let reader = skin.reader(|b| buffers.get(b.index()).map(|d| d.0.as_slice()));
            let mut inverse = reader.read_inverse_bind_matrices();
            for joint in skin.joints() {
                let offset = inverse
                    .as_mut()
                    .and_then(Iterator::next)
                    .map_or(Mat4::IDENTITY, |m| Mat4::from_cols_array_2d(&m));
                out.rig.slots.push(Slot { node: joint.index(), offset });
                bones += 1;
            }
        }
        for primitive in mesh.primitives() {
            use gltf::mesh::Mode;
            let mode = primitive.mode();
            if !matches!(mode, Mode::Triangles | Mode::TriangleStrip | Mode::TriangleFan) {
                continue;
            }
            let reader = primitive.reader(|b| buffers.get(b.index()).map(|d| d.0.as_slice()));
            let Some(positions) = reader.read_positions() else { continue };
            let positions: Vec<Vec3> = positions.map(Vec3::from).collect();
            let normals: Option<Vec<Vec3>> = reader
                .read_normals()
                .map(|n| n.map(Vec3::from).collect());
            let indices: Vec<usize> = match reader.read_indices() {
                Some(i) => i.into_u32().map(|i| i as usize).collect(),
                None => (0..positions.len()).collect(),
            };
            let pbr = primitive.material().pbr_metallic_roughness();
            let [r, g, b, _] = pbr.base_color_factor();
            let texture = pbr.base_color_texture();
            let set = texture.as_ref().map_or(0, |t| t.tex_coord());
            let textured = out.texture(
                texture.as_ref().map(|t| format!("gltf{}", t.texture().source().index())),
                || {
                    let source = texture.as_ref()?.texture().source().source();
                    gltf::image::Data::from_source(source, path.parent(), &buffers)
                        .ok()
                        .and_then(gltf_image)
                },
            );
            let uvs: Option<Vec<[f32; 2]>> = reader
                .read_tex_coords(set)
                .filter(|_| textured)
                .map(|t| t.into_f32().collect())
                .filter(|t: &Vec<_>| t.len() == positions.len());
            let color = [to_srgb(r), to_srgb(g), to_srgb(b)];

            let joints: Option<Vec<[u16; 4]>> = reader.read_joints(0).map(|j| j.into_u16().collect());
            let weights: Option<Vec<[f32; 4]>> = reader.read_weights(0).map(|w| w.into_f32().collect());
            let targets: Vec<Vec<Vec3>> = reader
                .read_morph_targets()
                .map(|(p, _, _)| p.map_or_else(Vec::new, |p| p.map(Vec3::from).collect()))
                .collect();
            let mut bindings = Vec::with_capacity(positions.len());
            for v in 0..positions.len() {
                let mut binding = Binding::rigid(own);
                if let (Some(j), Some(w)) = (
                    joints.as_ref().and_then(|j| j.get(v)),
                    weights.as_ref().and_then(|w| w.get(v)),
                ) {
                    if bones > 0 && w.iter().sum::<f32>() > 0.0 && j.iter().all(|&j| u32::from(j) < bones) {
                        binding.slots = j.map(|j| own + 1 + u32::from(j));
                        binding.weights = *w;
                    }
                }
                if !targets.is_empty() {
                    if out.rig.deltas.len() + targets.len() > MAX_DELTAS {
                        return Err("This model has too much shape key data to show.".into());
                    }
                    binding.morph_node = node.index() as u32;
                    binding.delta_start = out.rig.deltas.len() as u32;
                    binding.delta_count = targets.len() as u32;
                    out.rig
                        .deltas
                        .extend(targets.iter().map(|t| t.get(v).copied().unwrap_or(Vec3::ZERO)));
                }
                bindings.push(binding);
            }

            let count = match mode {
                Mode::Triangles => indices.len() / 3,
                _ => indices.len().saturating_sub(2),
            };
            for t in 0..count {
                let corner = match mode {
                    Mode::Triangles => [3 * t, 3 * t + 1, 3 * t + 2],
                    Mode::TriangleStrip => [t, t + 1 + t % 2, t + 2 - t % 2],
                    _ => [0, t + 1, t + 2],
                }
                .map(|c| indices[c]);
                if corner.iter().any(|&i| i >= positions.len()) {
                    return Err("The file is damaged: a face points to a missing vertex.".into());
                }
                let n = normals
                    .as_ref()
                    .filter(|n| n.len() == positions.len())
                    .map(|n| corner.map(|i| n[i]));
                let uv = uvs.as_ref().map(|t| corner.map(|i| t[i]));
                out.pending = Some(corner.map(|i| bindings[i]));
                out.triangle(corner.map(|i| positions[i]), n, uv, color)?;
            }
        }
    }
    Ok(())
}

fn load_obj(path: &Path, out: &mut Builder) -> Result<(), String> {
    let options = tobj::LoadOptions {
        triangulate: true,
        single_index: true,
        ignore_points: true,
        ignore_lines: true,
    };
    let (models, materials) = tobj::load_obj(path, &options)
        .map_err(|e| format!("Could not read the OBJ file: {e}"))?;
    // A missing or broken .mtl file just means plain grey.
    let materials = materials.unwrap_or_default();
    let folder = path.parent().unwrap_or(Path::new(""));

    for mesh in models.iter().map(|m| &m.mesh) {
        let material = mesh.material_id.and_then(|id| materials.get(id));
        let map = material
            .and_then(|m| m.diffuse_texture.as_ref())
            .map(|t| t.replace('\\', "/"));
        let textured = out.texture(map.clone(), || read_image(&folder.join(map.as_deref()?)));
        let color = if textured {
            WHITE
        } else {
            material.and_then(|m| m.diffuse).unwrap_or(GREY)
        };
        let vec3 = |data: &[f32], i: usize| data.get(3 * i..3 * i + 3).map(Vec3::from_slice);
        for face in mesh.indices.chunks_exact(3) {
            let mut pos = [Vec3::ZERO; 3];
            let mut normals = [Vec3::ZERO; 3];
            let mut uvs = [[0.0; 2]; 3];
            for k in 0..3 {
                let i = face[k] as usize;
                pos[k] = vec3(&mesh.positions, i)
                    .ok_or("The file is damaged: a face points to a missing vertex.")?;
                normals[k] = vec3(&mesh.normals, i).unwrap_or(Vec3::ZERO);
                if let Some(t) = mesh.texcoords.get(2 * i..2 * i + 2) {
                    uvs[k] = [t[0], 1.0 - t[1]];
                }
            }
            out.triangle(pos, Some(normals), Some(uvs), color)?;
        }
    }
    Ok(())
}

/// STL files are usually Z-up, so they are turned to stand upright.
fn load_stl(path: &Path, out: &mut Builder) -> Result<(), String> {
    let fail = |e: std::io::Error| format!("Could not read the STL file: {e}");
    let file = std::fs::File::open(path).map_err(fail)?;
    let mesh = stl_io::read_stl(&mut std::io::BufReader::new(file)).map_err(fail)?;
    for face in &mesh.faces {
        let mut pos = [Vec3::ZERO; 3];
        for (p, &i) in pos.iter_mut().zip(&face.vertices) {
            let v = mesh
                .vertices
                .get(i)
                .ok_or("The file is damaged: a face points to a missing vertex.")?;
            *p = Vec3::new(v[0], v[2], -v[1]);
        }
        out.triangle(pos, None, None, GREY)?;
    }
    Ok(())
}

fn load_fbx(path: &Path, out: &mut Builder) -> Result<(), String> {
    let name = path.to_str().ok_or("The file path has characters that cannot be read.")?;
    let options = ufbx::LoadOpts {
        target_axes: ufbx::CoordinateAxes::right_handed_y_up(),
        target_unit_meters: 1.0,
        generate_missing_normals: true,
        load_external_files: true,
        ignore_missing_external_files: true,
        ..Default::default()
    };
    let scene = ufbx::load_file(name, options)
        .map_err(|e| format!("Could not read the FBX file: {}", &*e.description))?;
    let folder = path.parent().unwrap_or(Path::new(""));
    let v3 = |v: ufbx::Vec3| Vec3::new(v.x as f32, v.y as f32, v.z as f32);

    let matrix = |m: &ufbx::Matrix| {
        let c = |x: f64, y: f64, z: f64| Vec3::new(x as f32, y as f32, z as f32);
        Mat4::from_cols(
            c(m.m00, m.m10, m.m20).extend(0.0),
            c(m.m01, m.m11, m.m21).extend(0.0),
            c(m.m02, m.m12, m.m22).extend(0.0),
            c(m.m03, m.m13, m.m23).extend(1.0),
        )
    };
    let worlds = |s: &ufbx::Scene| s.nodes.iter().map(|n| matrix(&n.node_to_world)).collect::<Vec<_>>();
    out.rig.rest = worlds(&scene);
    out.rig.rest_weights = vec![Vec::new(); scene.nodes.len()];

    let mut budget = MAX_BAKED;
    for stack in &scene.anim_stacks {
        let duration = (stack.time_end - stack.time_begin) as f32;
        if !(duration > 0.0 && duration.is_finite()) {
            continue;
        }
        let count = ((duration * FBX_RATE).ceil() as usize + 1).min(budget / scene.nodes.len().max(1));
        if count < 2 {
            continue;
        }
        budget -= count * scene.nodes.len();
        let mut frames = Vec::with_capacity(count);
        for f in 0..count {
            let time = stack.time_begin + f as f64 / f64::from(FBX_RATE);
            let posed = ufbx::evaluate_scene(&scene, &stack.anim, time, Default::default())
                .map_err(|e| format!("Could not read the FBX animation: {}", &*e.description))?;
            frames.push(worlds(&posed));
        }
        out.rig.clips.push(Clip {
            name: stack.element.name.to_string(),
            duration: (count - 1) as f32 / FBX_RATE,
            motion: Motion::Frames { rate: FBX_RATE, frames },
        });
    }

    for node in &scene.nodes {
        let Some(mesh) = &node.mesh else { continue };
        if !node.visible {
            continue;
        }
        // One slot for the node itself, then one for every bone.
        let own = out.rig.slots.len() as u32;
        out.rig.slots.push(Slot {
            node: node.element.typed_id as usize,
            offset: matrix(&node.geometry_to_node),
        });
        let skin = mesh.skin_deformers.first();
        if let Some(skin) = skin {
            for cluster in &skin.clusters {
                let bone: &ufbx::Node = cluster.bone_node.as_ref().map_or(node, |b| b);
                out.rig.slots.push(Slot {
                    node: bone.element.typed_id as usize,
                    offset: matrix(&cluster.geometry_to_bone),
                });
            }
        }
        // The four strongest bones for one vertex.
        let binding = |vertex: usize| {
            let mut binding = Binding::rigid(own);
            let Some((skin, v)) = skin.and_then(|s| Some((s, s.vertices.get(vertex)?))) else {
                return binding;
            };
            let begin = v.weight_begin as usize;
            let mut list: Vec<(u32, f32)> = (begin..begin + v.num_weights as usize)
                .filter_map(|i| skin.weights.get(i))
                .filter(|w| (w.cluster_index as usize) < skin.clusters.len())
                .map(|w| (own + 1 + w.cluster_index, w.weight as f32))
                .collect();
            list.sort_by(|a, b| b.1.total_cmp(&a.1));
            if list.first().is_some_and(|w| w.1 > 0.0) {
                binding.weights = [0.0; 4];
                for (i, (slot, weight)) in list.into_iter().take(4).enumerate() {
                    binding.slots[i] = slot;
                    binding.weights[i] = weight;
                }
            }
            binding
        };
        let materials = if node.materials.is_empty() { &mesh.materials } else { &node.materials };
        let mut indices = vec![0u32; mesh.max_face_triangles * 3];

        for (f, &face) in mesh.faces.iter().enumerate() {
            let slot = mesh.face_material.get(f).copied().unwrap_or(0) as usize;
            let material = materials.get(slot);
            let map = material.map(|m| {
                if m.pbr.base_color.has_value || m.pbr.base_color.texture.is_some() {
                    &m.pbr.base_color
                } else {
                    &m.fbx.diffuse_color
                }
            });
            let texture = map.and_then(|m| m.texture.as_ref());
            let textured = out.texture(
                texture.map(|t| format!("fbx{}", t.element.element_id)),
                || {
                    let t = texture?;
                    if !t.content.is_empty() {
                        return decode(&t.content);
                    }
                    // Exporters often store a path from another computer.
                    let stored = t.filename.replace('\\', "/");
                    let file = stored.rsplit('/').next()?;
                    [stored.as_str(), file, &format!("textures/{file}")]
                        .iter()
                        .find_map(|p| read_image(&folder.join(p)))
                },
            );
            let color = match map {
                _ if textured => WHITE,
                Some(m) if m.has_value => {
                    let c = v3(ufbx::Vec3 { x: m.value_vec4.x, y: m.value_vec4.y, z: m.value_vec4.z });
                    [to_srgb(c.x), to_srgb(c.y), to_srgb(c.z)]
                }
                _ => GREY,
            };

            let triangles = ufbx::triangulate_face(&mut indices, mesh, face) as usize;
            for tri in indices.chunks_exact(3).take(triangles) {
                let at = |k: usize| tri[k] as usize;
                let pos = [0, 1, 2].map(|k| {
                    v3(mesh.vertex_position[at(k)])
                });
                let normals = mesh.vertex_normal.exists.then(|| {
                    [0, 1, 2].map(|k| {
                        v3(mesh.vertex_normal[at(k)])
                    })
                });
                let uvs = mesh.vertex_uv.exists.then(|| {
                    [0, 1, 2].map(|k| {
                        let uv = mesh.vertex_uv[at(k)];
                        [uv.x as f32, 1.0 - uv.y as f32]
                    })
                });
                out.pending = Some([0, 1, 2].map(|k| binding(mesh.vertex_indices[at(k)] as usize)));
                out.triangle(pos, normals, uvs, color)?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn file(name: &str, data: &[u8]) -> PathBuf {
        let path = std::env::temp_dir().join(format!("mv-{}-{name}", std::process::id()));
        std::fs::write(&path, data).unwrap();
        path
    }

    /// A one-triangle GLB, moved 10 units along X by its node.
    fn glb(index: u16) -> Vec<u8> {
        let mut json = String::from(
            r#"{"asset":{"version":"2.0"},"scene":0,"scenes":[{"nodes":[0]}],
            "nodes":[{"mesh":0,"translation":[10,0,0]}],
            "meshes":[{"primitives":[{"attributes":{"POSITION":0},"indices":1}]}],
            "buffers":[{"byteLength":44}],
            "bufferViews":[{"buffer":0,"byteLength":36},{"buffer":0,"byteOffset":36,"byteLength":6}],
            "accessors":[{"bufferView":0,"componentType":5126,"count":3,"type":"VEC3","min":[0,0,0],"max":[1,1,0]},
                         {"bufferView":1,"componentType":5123,"count":3,"type":"SCALAR"}]}"#,
        );
        while json.len() % 4 != 0 {
            json.push(' ');
        }
        let mut bin = Vec::new();
        for f in [0f32, 0., 0., 1., 0., 0., 0., 1., 0.] {
            bin.extend(f.to_le_bytes());
        }
        for i in [0u16, 1, index, 0] {
            bin.extend(i.to_le_bytes());
        }
        let mut out = b"glTF".to_vec();
        for n in [2, (28 + json.len() + bin.len()) as u32, json.len() as u32, 0x4E4F534A] {
            out.extend(n.to_le_bytes());
        }
        out.extend(json.as_bytes());
        for n in [bin.len() as u32, 0x004E4942] {
            out.extend(n.to_le_bytes());
        }
        out.extend(bin);
        out
    }

    #[test]
    fn glb_applies_node_transform() {
        let model = load(&file("ok.GLB", &glb(2))).unwrap();
        assert_eq!(model.triangles(), 1);
        assert_eq!(model.min, Vec3::new(10.0, 0.0, 0.0));
        assert_eq!(model.max, Vec3::new(11.0, 1.0, 0.0));
    }

    #[test]
    fn obj_quad_becomes_two_triangles_without_mtl() {
        let obj = "mtllib missing.mtl\nv 0 0 0\nv 1 0 0\nv 1 1 0\nv 0 1 0\nf 1 2 3 4\n";
        let model = load(&file("quad.obj", obj.as_bytes())).unwrap();
        assert_eq!(model.triangles(), 2);
        assert_eq!(model.vertices[0].normal, [0.0, 0.0, 1.0]);
        assert_eq!(model.vertices[0].color, GREY);
    }

    #[test]
    fn bad_files_give_messages() {
        assert!(load(&file("junk.glb", b"not a model")).is_err());
        assert!(load(&file("empty.obj", b"")).is_err());
        assert!(load(&file("bad.glb", &glb(9))).is_err());
        assert!(load(&file("bad.obj", b"v 0 0 0\nf 1 2 3\n")).is_err());
        assert!(load(&file("a.blend", b"x")).is_err());
        assert!(load(&file("junk.stl", b"not a model")).is_err());
        assert!(load(&file("junk.fbx", b"not a model")).is_err());
        assert!(load(Path::new("does-not-exist.obj")).is_err());
    }

    #[test]
    fn stl_stands_upright() {
        let stl = "solid a\nfacet normal 0 0 1\nouter loop\nvertex 0 0 0\nvertex 1 0 0\nvertex 0 0 2\nendloop\nendfacet\nendsolid a\n";
        let model = load(&file("t.stl", stl.as_bytes())).unwrap();
        assert_eq!((model.min.y, model.max.y), (0.0, 2.0));
        assert_eq!(model.points, 3);
    }

    #[test]
    fn obj_texture_is_loaded_and_missing_one_is_reported() {
        let png = std::env::temp_dir().join(format!("mv-{}-t.png", std::process::id()));
        RgbaImage::from_pixel(2, 2, image::Rgba([255, 0, 0, 255])).save(&png).unwrap();
        for (map, images, missing) in [(png.file_name().unwrap().to_str().unwrap(), 1, 0), ("no.png", 0, 1)] {
            let mtl = file(&format!("{images}.mtl"), format!("newmtl a\nmap_Kd {map}\n").as_bytes());
            let obj = format!(
                "mtllib {}\nusemtl a\nv 0 0 0\nv 1 0 0\nv 0 1 0\nvt 0 0\nf 1/1 2/1 3/1\n",
                mtl.file_name().unwrap().to_str().unwrap()
            );
            let model = load(&file(&format!("{images}.obj"), obj.as_bytes())).unwrap();
            assert_eq!((model.images.len(), model.missing_textures), (images, missing));
        }
    }

    #[test]
    fn ascii_fbx_is_z_up_and_centimetres_aware() {
        let fbx = r#"; FBX 7.4.0 project file
FBXHeaderExtension:  { FBXVersion: 7400 }
GlobalSettings:  {
    Properties70:  {
        P: "UpAxis", "int", "Integer", "",2
        P: "UpAxisSign", "int", "Integer", "",1
        P: "FrontAxis", "int", "Integer", "",1
        P: "FrontAxisSign", "int", "Integer", "",-1
        P: "CoordAxis", "int", "Integer", "",0
        P: "CoordAxisSign", "int", "Integer", "",1
        P: "UnitScaleFactor", "double", "Number", "",1
    }
}
Objects:  {
    Geometry: 100, "Geometry::g", "Mesh" {
        Vertices: *9 { a: 0,0,0,100,0,0,0,0,200 }
        PolygonVertexIndex: *3 { a: 0,1,-3 }
    }
    Model: 200, "Model::m", "Mesh" {
    }
}
Connections:  {
    C: "OO",200,0
    C: "OO",100,200
}
"#;
        let model = load(&file("t.fbx", fbx.as_bytes())).unwrap();
        assert_eq!(model.triangles(), 1);
        let size = model.max - model.min;
        assert!(size.abs_diff_eq(Vec3::new(1.0, 2.0, 0.0), 1.0e-4), "{size}");
    }

    #[test]
    fn fbx_animation_moves_the_model() {
        let fbx = r#"; FBX 7.4.0 project file
FBXHeaderExtension:  { FBXVersion: 7400 }
GlobalSettings:  {
    Properties70:  {
        P: "UnitScaleFactor", "double", "Number", "",100
    }
}
Objects:  {
    Geometry: 100, "Geometry::g", "Mesh" {
        Vertices: *9 { a: 0,0,0,1,0,0,0,1,0 }
        PolygonVertexIndex: *3 { a: 0,1,-3 }
    }
    Model: 200, "Model::m", "Mesh" {
    }
    AnimationStack: 300, "AnimStack::Walk", "" {
        Properties70:  {
            P: "LocalStart", "KTime", "Time", "",0
        P: "LocalStop", "KTime", "Time", "",46186158000
        }
    }
    AnimationLayer: 400, "AnimLayer::l", "" {
    }
    AnimationCurveNode: 500, "AnimCurveNode::T", "" {
    }
    AnimationCurve: 600, "AnimCurve::", "" {
        KeyTime: *2 { a: 0,46186158000 }
        KeyValueFloat: *2 { a: 0,5 }
        KeyAttrFlags: *1 { a: 4 }
        KeyAttrDataFloat: *4 { a: 0,0,0,0 }
        KeyAttrRefCount: *1 { a: 2 }
    }
}
Connections:  {
    C: "OO",200,0
    C: "OO",100,200
    C: "OO",400,300
    C: "OO",500,400
    C: "OP",500,200, "Lcl Translation"
    C: "OP",600,500, "d|X"
}
"#;
        let model = load(&file("a.fbx", fbx.as_bytes())).unwrap();
        let rig = model.rig.expect("has a clip");
        assert_eq!(rig.clips[0].name, "Walk");
        assert!((rig.clips[0].duration - 1.0).abs() < 0.05);
        let end = rig.pose(Some(0), rig.clips[0].duration);
        assert!((end[0].pos[0] - 5.0).abs() < 1.0e-3, "{:?}", end[0].pos);
    }
}
