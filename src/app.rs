use std::path::{Path, PathBuf};
use std::sync::mpsc;

use eframe::egui::{
    self, Align2, Color32, PointerButton, Pos2, Rect, RichText, Sense, Stroke, Ui,
};
use glam::Vec3;

use crate::camera::Camera;
use crate::export::{self, Format};
use crate::loader::{self, Model};
use crate::renderer::{self, Renderer, Vertex};
use crate::{logs, samples, theme};

const WEBSITE: &str = "https://sanjaya3d.github.io/PolyView/";
/// Ready-made wireframe colours. The first is the default.
const WIRE_COLORS: [[u8; 3]; 5] = [
    [0xFF, 0xB6, 0x89],
    [0xFF, 0xFF, 0xFF],
    [0x10, 0x10, 0x10],
    [0x85, 0xCF, 0xFF],
    [0x4A, 0xDE, 0x80],
];

#[derive(Clone, Copy, PartialEq)]
enum Shading {
    Solid,
    Wireframe,
    SolidWire,
    Clay,
}

impl Shading {
    const ALL: [(Shading, &str); 4] = [
        (Shading::Solid, "Solid"),
        (Shading::Wireframe, "Wireframe"),
        (Shading::SolidWire, "Solid + Wire"),
        (Shading::Clay, "Clay"),
    ];
}

struct Light {
    name: &'static str,
    icon: char,
    dot: Color32,
    direction: Vec3,
    color: [f32; 3],
    ambient: [f32; 3],
    /// Middle colour of the background.
    glow: Color32,
}

const LIGHTS: [Light; 3] = [
    Light {
        name: "Studio Softbox",
        icon: theme::ICON_SUN,
        dot: theme::TEXT,
        direction: Vec3::new(0.5, 0.8, 0.6),
        color: [0.58, 0.58, 0.58],
        ambient: [0.25, 0.25, 0.25],
        glow: Color32::from_rgb(0x22, 0x22, 0x26),
    },
    Light {
        name: "Overcast Courtyard",
        icon: theme::ICON_CLOUD,
        dot: theme::TERTIARY,
        direction: Vec3::new(0.2, 0.9, 0.4),
        color: [0.36, 0.40, 0.46],
        ambient: [0.40, 0.43, 0.48],
        glow: Color32::from_rgb(0x1D, 0x22, 0x2A),
    },
    Light {
        name: "Warm Rim",
        icon: theme::ICON_FLARE,
        dot: theme::ORANGE,
        direction: Vec3::new(0.8, 0.5, -0.3),
        color: [0.90, 0.62, 0.40],
        ambient: [0.22, 0.18, 0.17],
        glow: Color32::from_rgb(0x2A, 0x21, 0x1C),
    },
];

/// Turns Z-up data upright, or back again. Both are exact.
fn turn(vertices: &mut [Vertex], z_up: bool) {
    let way = |[x, y, z]: [f32; 3]| if z_up { [x, z, -y] } else { [x, -z, y] };
    for v in vertices {
        v.pos = way(v.pos);
        v.normal = way(v.normal);
    }
}

pub struct ViewerApp {
    renderer: Renderer,
    camera: Camera,
    model: Option<Model>,
    sample: Option<usize>,
    needs_fit: bool,
    loading: Option<mpsc::Receiver<Result<Model, String>>>,
    message: Option<String>,
    shading: Shading,
    light: usize,
    exposure: f32,
    wire_color: [u8; 3],
    grid: bool,
    axes: bool,
    auto_rotate: bool,
    inspector: bool,
    export_format: Format,
    z_up: bool,
    clip: usize,
    time: f32,
    playing: bool,
    /// The pose or orientation changed and must be sent to the graphics card.
    dirty: bool,
    /// Whether the card's copy of a still model is turned for Z-up.
    turned: bool,
    show_logs: bool,
    /// Set by the toolbar, handled when the viewport size is known.
    screenshot: bool,
}

impl ViewerApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        open: Option<PathBuf>,
    ) -> Result<Self, &'static str> {
        theme::apply(&cc.egui_ctx);
        let state = cc.wgpu_render_state.clone().ok_or("GPU could not be started")?;
        let gpu = state.adapter.get_info();
        logs::add(format!("Graphics: {} ({:?})", gpu.name, gpu.backend));
        let mut app = Self {
            renderer: Renderer::new(state),
            camera: Camera::default(),
            model: None,
            sample: None,
            needs_fit: true,
            loading: None,
            message: None,
            shading: Shading::Solid,
            light: 0,
            exposure: 1.0,
            wire_color: WIRE_COLORS[0],
            grid: true,
            axes: true,
            auto_rotate: false,
            inspector: true,
            export_format: Format::Glb,
            z_up: false,
            clip: 0,
            time: 0.0,
            playing: false,
            dirty: false,
            turned: false,
            show_logs: false,
            screenshot: false,
        };
        app.show_sample(0);
        if let Some(path) = open {
            app.open(&path, &cc.egui_ctx);
        }
        Ok(app)
    }

    fn show_sample(&mut self, index: usize) {
        self.loading = None;
        self.message = None;
        self.show(samples::build(index));
        self.sample = Some(index);
    }

    /// Show a message in the panel and keep it in the log.
    fn tell(&mut self, message: impl Into<String>) {
        let message = message.into();
        logs::add(&message);
        self.message = Some(message);
    }

    fn show(&mut self, mut model: Model) {
        if !self.renderer.set_model(&mut model) {
            self.tell("This model is too large for your graphics card.");
            return;
        }
        // Make room for the whole movement of the first clip.
        if let Some(rig) = &model.rig {
            for i in 1..=8 {
                let time = rig.clips[0].duration * i as f32 / 8.0;
                for v in rig.pose(Some(0), time) {
                    model.min = model.min.min(Vec3::from(v.pos));
                    model.max = model.max.max(Vec3::from(v.pos));
                }
            }
        }
        (self.z_up, self.clip, self.time) = (false, 0, 0.0);
        self.playing = model.rig.is_some();
        self.turned = false;
        self.dirty = self.playing;
        if model.missing_textures > 0 {
            self.tell(format!(
                "{} texture(s) not found. Showing plain colour.",
                model.missing_textures
            ));
        }
        self.sample = None;
        self.needs_fit = true;
        self.model = Some(model);
        self.place_floor();
    }

    /// The model's box as shown on screen.
    fn bounds(&self) -> Option<(Vec3, Vec3)> {
        let m = self.model.as_ref()?;
        Some(if self.z_up {
            (
                Vec3::new(m.min.x, m.min.z, -m.max.y),
                Vec3::new(m.max.x, m.max.z, -m.min.y),
            )
        } else {
            (m.min, m.max)
        })
    }

    /// Floor just under the model, with squares sized to suit it.
    fn place_floor(&mut self) {
        let Some((min, max)) = self.bounds() else { return };
        let size = (max - min).max_element();
        let mut centre = (min + max) * 0.5;
        centre.y = min.y - size * 0.02;
        let step = 10f32.powf((size.max(1.0e-4) / 4.0).log10().round());
        self.renderer
            .set_floor(&renderer::grid(centre, 6, step), &renderer::axes(centre, 6.0 * step));
    }

    /// The vertices exactly as they appear: current pose and orientation.
    fn current_vertices(&self) -> Result<Vec<Vertex>, String> {
        let Some(model) = &self.model else { return Ok(Vec::new()) };
        let (mut vertices, turned) = match &model.rig {
            Some(rig) => (rig.pose(Some(self.clip), self.time), false),
            // A still model is only kept on the graphics card.
            None => (self.renderer.read_vertices()?, self.turned),
        };
        if turned != self.z_up {
            turn(&mut vertices, self.z_up);
        }
        Ok(vertices)
    }

    /// Swatches, plus a picker for any other colour, for the wireframe lines.
    fn wire_picker(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label("Wire Color");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                ui.color_edit_button_srgb(&mut self.wire_color)
                    .on_hover_text("Pick any color");
                for color in WIRE_COLORS.iter().rev() {
                    let (rect, response) =
                        ui.allocate_exact_size(egui::vec2(18.0, 18.0), egui::Sense::click());
                    let [r, g, b] = *color;
                    let ring = if self.wire_color == *color {
                        Stroke::new(2.0, theme::ORANGE)
                    } else {
                        Stroke::new(1.0, theme::OUTLINE)
                    };
                    let fill = egui::Color32::from_rgb(r, g, b);
                    ui.painter().circle(rect.center(), 8.0, fill, ring);
                    if response.clicked() {
                        self.wire_color = *color;
                    }
                }
            });
        });
    }

    fn advance(&mut self, ctx: &egui::Context) {
        let rig = self.model.as_ref().and_then(|m| m.rig.as_ref());
        if let Some(clip) = rig.and_then(|r| r.clips.get(self.clip)) {
            if self.playing {
                let dt = ctx.input(|i| i.stable_dt).min(0.1);
                self.time = (self.time + dt) % clip.duration.max(1.0e-3);
                self.dirty = true;
                ctx.request_repaint();
            }
        }
        if std::mem::take(&mut self.dirty) {
            let still = self.model.as_ref().is_some_and(|m| m.rig.is_none());
            // Nothing to do for a still model that already faces the right way.
            if !(still && self.turned == self.z_up) {
                match self.current_vertices() {
                    Ok(vertices) => {
                        self.renderer.update_vertices(&vertices);
                        self.turned = still && self.z_up;
                    }
                    Err(e) => self.tell(format!("Could not turn the model: {e}")),
                }
            }
        }
    }

    /// Load on another thread so the window stays responsive.
    fn open(&mut self, path: &Path, ctx: &egui::Context) {
        logs::add(format!("Opening {}", path.display()));
        let (send, receive) = mpsc::channel();
        let (path, ctx) = (path.to_owned(), ctx.clone());
        std::thread::spawn(move || {
            // Catch a crash inside a file library and show it as a message.
            let result = std::panic::catch_unwind(|| loader::load(&path))
                .unwrap_or_else(|_| Err("The file is damaged and could not be read.".into()));
            let _ = send.send(result);
            ctx.request_repaint();
        });
        self.loading = Some(receive);
        self.message = None;
    }

    fn finish_loading(&mut self) {
        let Some(receive) = &self.loading else { return };
        let Ok(result) = receive.try_recv() else { return };
        self.loading = None;
        match result {
            Ok(model) => {
                logs::add(format!(
                    "Loaded {}: {} triangles, {} textures, {} animations",
                    model.name,
                    model.triangles(),
                    model.images.len(),
                    model.rig.as_ref().map_or(0, |r| r.clips.len()),
                ));
                self.show(model);
            }
            Err(message) => self.tell(message),
        }
    }

    fn pick_file(&mut self, ctx: &egui::Context, frame: &eframe::Frame) {
        let picked = rfd::FileDialog::new()
            .add_filter("3D models", &["glb", "gltf", "obj", "stl", "fbx"])
            .set_parent(frame)
            .pick_file();
        if let Some(path) = picked {
            self.open(&path, ctx);
        }
    }

    fn export(&mut self, frame: &eframe::Frame) {
        let Some(model) = &self.model else { return };
        let format = self.export_format;
        let stem = Path::new(&model.name)
            .file_stem()
            .map_or_else(|| "model".into(), |s| s.to_string_lossy().into_owned());
        let picked = rfd::FileDialog::new()
            .add_filter(format.label(), &[format.extension()])
            .set_file_name(format!("{stem}-export.{}", format.extension()))
            .set_parent(frame)
            .save_file();
        if let Some(path) = picked {
            let vertices = match self.current_vertices() {
                Ok(vertices) => vertices,
                Err(e) => return self.tell(format!("Could not export: {e}")),
            };
            match export::save(&path, format, &vertices) {
                Ok(()) => self.tell(format!("Export saved: {}", path.display())),
                Err(e) => self.tell(format!("Could not save: {e}")),
            }
        }
    }

    /// What to draw this frame, from the current settings.
    fn scene(&self, aspect: f32) -> renderer::Frame {
        let light = &LIGHTS[self.light];
        renderer::Frame {
            view_proj: self.camera.view_proj(aspect),
            eye: self.camera.eye(),
            light_dir: light.direction,
            light_color: light.color,
            ambient: light.ambient,
            mode: self.shading as u8 as f32,
            exposure: self.exposure,
            wire: self.wire_color,
            grid: self.grid,
            axes: self.axes,
        }
    }

    /// Save the model at twice the viewport size, without background or grid.
    fn save_screenshot(&mut self, size: [u32; 2], aspect: f32, frame: &eframe::Frame) {
        let mut scene = self.scene(aspect);
        (scene.grid, scene.axes) = (false, false);
        // Capture first, so the picture matches the moment the button was pressed.
        let image = match self.renderer.capture([size[0] * 2, size[1] * 2], &scene) {
            Ok(image) => image,
            Err(e) => return self.tell(format!("Screenshot failed: {e}")),
        };
        let name = self.model.as_ref().map_or("model", |m| m.name.as_str());
        let stem = Path::new(name).file_stem().map_or_else(|| "model".into(), |s| s.to_string_lossy());
        let picked = rfd::FileDialog::new()
            .add_filter("PNG image", &["png"])
            .set_file_name(format!("{stem}.png"))
            .set_parent(frame)
            .save_file();
        let Some(mut path) = picked else { return };
        path.set_extension("png");
        match image.save(&path) {
            Ok(()) => self.tell(format!("Screenshot saved: {}", path.display())),
            Err(e) => self.tell(format!("Could not save: {e}")),
        }
    }

    fn logs_window(&mut self, ctx: &egui::Context) {
        egui::Window::new("Logs")
            .open(&mut self.show_logs)
            .default_size([520.0, 300.0])
            .collapsible(false)
            .show(ctx, |ui| {
                let text = logs::text();
                if ui.button("Copy").clicked() {
                    ui.ctx().copy_text(text.clone());
                }
                egui::ScrollArea::both()
                    .stick_to_bottom(true)
                    .auto_shrink(false)
                    .show(ui, |ui| {
                        ui.label(RichText::new(text).font(theme::mono(12.0)));
                    });
            });
    }

    fn inspector(&mut self, ui: &mut Ui, frame: &eframe::Frame) {
        if let Some(model) = &self.model {
            ui.horizontal(|ui| {
                theme::heading(ui, "Model");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        RichText::new(model.format)
                            .font(theme::mono(12.0))
                            .color(theme::MUTED)
                            .background_color(theme::CHIP_HIGH),
                    );
                });
            });
            ui.add(
                egui::Label::new(RichText::new(&model.name).font(theme::bold(20.0))).wrap(),
            );
            let s = model.max - model.min;
            for line in [
                format!("{} TRIS · {} VERTS", model.triangles(), model.points),
                format!("{:.2} x {:.2} x {:.2}", s.x, s.y, s.z),
            ] {
                ui.label(RichText::new(line).font(theme::mono(12.0)).color(theme::MUTED));
            }
        }
        if self.loading.is_some() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label("Loading...");
            });
        }
        if let Some(message) = &self.message {
            ui.add(egui::Label::new(RichText::new(message).color(theme::PRIMARY)).wrap());
        }
        ui.separator();

        theme::heading(ui, "Lighting");
        for (i, light) in LIGHTS.iter().enumerate() {
            let selected = self.light == i;
            let (fill, line) = if selected {
                (theme::CHIP_HIGH, theme::PRIMARY)
            } else {
                (theme::CHIP, theme::OUTLINE)
            };
            let response = ui.add(
                egui::Button::new((
                    theme::icon(light.icon, 16.0).color(theme::PRIMARY),
                    RichText::new(light.name.to_uppercase())
                        .font(theme::mono(12.0))
                        .color(if selected { theme::TEXT } else { theme::MUTED }),
                ))
                .fill(fill)
                .stroke(Stroke::new(1.0, line))
                .min_size(egui::vec2(ui.available_width(), 32.0)),
            );
            let dot = response.rect.right_center() - egui::vec2(16.0, 0.0);
            ui.painter().circle_filled(dot, 5.0, light.dot);
            if response.clicked() {
                self.light = i;
            }
        }
        ui.horizontal(|ui| {
            ui.label(RichText::new("EXPOSURE").font(theme::mono(12.0)).color(theme::MUTED));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    RichText::new(format!("{:.2}", self.exposure))
                        .font(theme::mono(12.0))
                        .color(theme::PRIMARY),
                );
            });
        });
        ui.spacing_mut().slider_width = ui.available_width() - 8.0;
        ui.add(
            egui::Slider::new(&mut self.exposure, 0.5..=1.8)
                .step_by(0.05)
                .show_value(false)
                .trailing_fill(true),
        );
        ui.separator();

        theme::heading(ui, "Overlays");
        theme::switch(ui, "Floor Grid", &mut self.grid);
        theme::switch(ui, "Axis Lines", &mut self.axes);
        theme::switch(ui, "Auto-Rotate", &mut self.auto_rotate);
        let was = self.z_up;
        theme::switch(ui, "Z-up Model", &mut self.z_up);
        if was != self.z_up {
            self.place_floor();
            (self.dirty, self.needs_fit) = (true, true);
        }
        self.wire_picker(ui);
        ui.separator();

        theme::heading(ui, "Export");
        ui.horizontal(|ui| {
            for format in Format::ALL {
                if theme::chip(ui, format.label(), self.export_format == format).clicked() {
                    self.export_format = format;
                }
            }
        });
        let label = format!("EXPORT {}", self.export_format.label());
        let button = egui::Button::new((
            theme::icon(theme::ICON_DOWNLOAD, 14.0),
            RichText::new(label).font(theme::mono(12.0)),
        ))
        .min_size(egui::vec2(ui.available_width(), 32.0));
        if ui.add_enabled(self.model.is_some(), button).clicked() {
            self.export(frame);
        }
        ui.separator();

        theme::heading(ui, "Controls");
        egui::Grid::new("controls").num_columns(2).spacing([16.0, 8.0]).show(ui, |ui| {
            for (action, keys) in [
                ("Open", "Ctrl + O / Drop"),
                ("Rotate", "Left / Middle Drag"),
                ("Pan", "Right / Shift+Middle"),
                ("Zoom", "Mouse Wheel"),
                ("Fit", "F or Double Click"),
                ("Play / Pause", "Space"),
            ] {
                ui.label(RichText::new(action).font(theme::body(12.0)).color(theme::MUTED));
                ui.label(RichText::new(keys).font(theme::mono(12.0)));
                ui.end_row();
            }
        });
    }

    fn viewport(&mut self, ui: &mut Ui, frame: &eframe::Frame) -> Rect {
        let (rect, response) =
            ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
        if rect.width() < 1.0 || rect.height() < 1.0 {
            return rect;
        }
        let aspect = rect.width() / rect.height();

        if self.needs_fit || response.double_clicked() || ui.input(|i| i.key_pressed(egui::Key::F)) {
            if let Some((min, max)) = self.bounds() {
                self.camera.frame(min, max, aspect);
                self.needs_fit = false;
            }
        }

        let delta = response.drag_delta();
        let shift = ui.input(|i| i.modifiers.shift);
        let left = response.dragged_by(PointerButton::Primary);
        if response.dragged_by(PointerButton::Secondary)
            || (shift && (left || response.dragged_by(PointerButton::Middle)))
        {
            self.camera.pan(delta.x, delta.y, rect.height());
        } else if left || response.dragged_by(PointerButton::Middle) {
            self.camera.orbit(delta.x, delta.y);
        }
        if response.hovered() {
            self.camera.zoom(ui.input(|i| i.smooth_scroll_delta().y));
        }
        if self.auto_rotate && !response.dragged() {
            // Capped, so the model does not jump after the window has been idle.
            self.camera.yaw += ui.input(|i| i.stable_dt).min(0.05) * 0.5;
            ui.ctx().request_repaint();
        }

        let light = &LIGHTS[self.light];
        background(ui, rect, light.glow);

        let scale = ui.ctx().pixels_per_point();
        let size = [
            (rect.width() * scale).round() as u32,
            (rect.height() * scale).round() as u32,
        ];
        if std::mem::take(&mut self.screenshot) {
            self.save_screenshot(size, aspect, frame);
        }
        let texture = self.renderer.render(size, &self.scene(aspect));
        let uv = Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
        ui.painter().image(texture, rect, uv, Color32::WHITE);
        rect
    }

    fn animation_bar(&mut self, ui: &mut Ui) {
        let Some(rig) = self.model.as_ref().and_then(|m| m.rig.as_ref()) else { return };
        let icon = if self.playing { theme::ICON_PAUSE } else { theme::ICON_PLAY };
        if ui.button(theme::icon(icon, 16.0).color(theme::ORANGE)).clicked() {
            self.playing = !self.playing;
        }
        let Some(current) = rig.clips.get(self.clip) else { return };
        let mut chosen = self.clip;
        egui::ComboBox::from_id_salt("clip")
            .width(120.0)
            .truncate()
            .selected_text(&current.name)
            .show_ui(ui, |ui| {
                for (i, clip) in rig.clips.iter().enumerate() {
                    ui.selectable_value(&mut chosen, i, &clip.name);
                }
            });
        ui.spacing_mut().slider_width = 180.0;
        let slider = egui::Slider::new(&mut self.time, 0.0..=current.duration)
            .show_value(false)
            .trailing_fill(true);
        if ui.add(slider).changed() {
            self.playing = false;
            self.dirty = true;
        }
        let text = format!("{:.2} / {:.2} s", self.time, current.duration);
        ui.label(RichText::new(text).font(theme::mono(12.0)));
        if chosen != self.clip {
            (self.clip, self.time, self.dirty) = (chosen, 0.0, true);
        }
    }

    /// The cards floating over the viewport. Returns true if Open was pressed.
    fn overlays(&mut self, ctx: &egui::Context, rect: Rect) -> bool {
        let mut open = false;
        let inner = rect.shrink(16.0);
        let toolbar = overlay(ctx, "toolbar", inner.left_top(), Align2::LEFT_TOP, |ui| {
            ui.label(theme::icon(theme::ICON_BRAND, 20.0).color(theme::ORANGE));
            ui.label(RichText::new("Polyview").font(theme::bold(15.0)));
            ui.separator();
            open = ui
                .add(
                    egui::Button::new((
                        theme::icon(theme::ICON_OPEN, 15.0).color(theme::ON_ORANGE),
                        RichText::new("OPEN").font(theme::mono(12.0)).color(theme::ON_ORANGE),
                    ))
                    .fill(theme::ORANGE),
                )
                .clicked();
            let fit = ui.add(egui::Button::new((
                theme::icon(theme::ICON_FIT, 15.0),
                RichText::new("FIT TO SCREEN").font(theme::mono(12.0)),
            )));
            if fit.clicked() {
                self.needs_fit = true;
            }
            let camera = egui::Button::new(theme::icon(theme::ICON_CAMERA, 16.0));
            if ui.add(camera).on_hover_text("Screenshot (transparent PNG)").clicked() {
                self.screenshot = true;
                ui.ctx().request_repaint();
            }
            let list = egui::Button::new(theme::icon(theme::ICON_LOGS, 16.0));
            if ui.add(list).on_hover_text("Show Logs").clicked() {
                self.show_logs = !self.show_logs;
            }
            let web = egui::Button::new(theme::icon(theme::ICON_WEB, 16.0));
            if ui.add(web).on_hover_text("Visit website").clicked() {
                ui.ctx().open_url(egui::OpenUrl::new_tab(WEBSITE));
            }
        });

        // Move the sample switcher down when it would cover the toolbar.
        let top = if rect.width() < 820.0 {
            toolbar.bottom() + 8.0
        } else {
            inner.top()
        };
        overlay(ctx, "samples", egui::pos2(inner.right(), top), Align2::RIGHT_TOP, |ui| {
            ui.label(RichText::new("MESH:").font(theme::mono(12.0)).color(theme::MUTED));
            for (i, name) in samples::NAMES.iter().enumerate() {
                if theme::chip(ui, name, self.sample == Some(i)).clicked() {
                    self.show_sample(i);
                }
            }
            let toggle = egui::Button::new(theme::icon(theme::ICON_PANEL, 16.0));
            if ui.add(toggle).on_hover_text("Show or hide the panel").clicked() {
                self.inspector = !self.inspector;
            }
        });

        let dock = overlay(ctx, "dock", inner.center_bottom(), Align2::CENTER_BOTTOM, |ui| {
            for (mode, name) in Shading::ALL {
                if theme::chip(ui, name, self.shading == mode).clicked() {
                    self.shading = mode;
                }
            }
            ui.separator();
            for (name, yaw, pitch) in [("Iso", 0.66, 0.42), ("Front", 0.0, 0.0), ("Top", 0.0, 1.54)] {
                if theme::chip(ui, name, false).clicked() {
                    (self.camera.yaw, self.camera.pitch) = (yaw, pitch);
                }
            }
        });

        let mut top = dock.top() - 8.0;
        if self.model.as_ref().is_some_and(|m| m.rig.is_some()) {
            let pos = egui::pos2(inner.center().x, top);
            let bar = overlay(ctx, "animation", pos, Align2::CENTER_BOTTOM, |ui| self.animation_bar(ui));
            top = bar.top() - 8.0;
        }

        let (yaw, pitch) = self.camera.angles();
        let status = format!("YAW {yaw}° · PITCH {pitch}° · {:.2}x", self.camera.magnification());
        let above = egui::pos2(inner.left(), top);
        overlay(ctx, "status", above, Align2::LEFT_BOTTOM, |ui| {
            let (spot, _) = ui.allocate_exact_size(egui::vec2(8.0, 8.0), Sense::hover());
            ui.painter().circle_filled(spot.center(), 4.0, theme::SUCCESS);
            let ready = if self.loading.is_some() { "LOADING" } else { "VIEWPORT READY" };
            ui.label(RichText::new(ready).font(theme::mono(12.0)).color(theme::MUTED));
            ui.separator();
            ui.label(RichText::new(status).font(theme::mono(12.0)));
        });
        open
    }
}

fn overlay(
    ctx: &egui::Context,
    id: &str,
    pos: Pos2,
    pivot: Align2,
    content: impl FnOnce(&mut Ui),
) -> Rect {
    egui::Area::new(egui::Id::unique(id))
        .fixed_pos(pos)
        .pivot(pivot)
        .constrain(false)
        .show(ctx, |ui| {
            theme::card().show(ui, |ui| ui.horizontal(content));
        })
        .response
        .rect
}

/// Soft studio vignette behind the model.
fn background(ui: &Ui, rect: Rect, glow: Color32) {
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, theme::SURFACE);
    let radius = rect.size().max_elem() * 0.7;
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(rect.center(), glow);
    const STEPS: u32 = 48;
    for i in 0..=STEPS {
        let a = i as f32 / STEPS as f32 * std::f32::consts::TAU;
        mesh.colored_vertex(rect.center() + egui::vec2(a.cos(), a.sin()) * radius, theme::SURFACE);
    }
    for i in 1..=STEPS {
        mesh.add_triangle(0, i, i + 1);
    }
    painter.add(mesh);
}

impl eframe::App for ViewerApp {
    fn ui(&mut self, ui: &mut Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.finish_loading();

        let dropped = ctx.input(|i| i.raw.dropped_files.first().map(|f| f.path().to_owned()));
        if let Some(path) = dropped {
            self.open(&path, &ctx);
        }
        let mut pick = ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::O));
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Space)) {
            self.playing = !self.playing;
        }
        self.advance(&ctx);

        if self.inspector {
            egui::Panel::right("inspector")
                .exact_size(288.0)
                .resizable(false)
                .frame(egui::Frame::new().fill(theme::CARD).inner_margin(16))
                .show(ui, |ui| {
                    egui::ScrollArea::vertical()
                        .auto_shrink(false)
                        .show(ui, |ui| self.inspector(ui, frame));
                });
        }

        let rect = egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ui, |ui| self.viewport(ui, frame))
            .inner;
        pick |= self.overlays(&ctx, rect);
        self.logs_window(&ctx);
        if pick {
            self.pick_file(&ctx, frame);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn turning_and_turning_back_changes_nothing() {
        let mut v = [Vertex { pos: [1.0, 2.0, 3.0], normal: [0.0, 1.0, 0.0], color: [1.0; 3], uv: [0.0; 2] }];
        turn(&mut v, true);
        assert_eq!((v[0].pos, v[0].normal), ([1.0, 3.0, -2.0], [0.0, 0.0, -1.0]));
        turn(&mut v, false);
        assert_eq!((v[0].pos, v[0].normal), ([1.0, 2.0, 3.0], [0.0, 1.0, 0.0]));
    }
}
