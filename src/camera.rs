use glam::{Mat4, Vec3};

const FOV_Y: f32 = std::f32::consts::FRAC_PI_4;
const PITCH_LIMIT: f32 = 1.54;

/// Orbit camera. Y is up, as in glTF.
pub struct Camera {
    pub target: Vec3,
    pub yaw: f32,
    pub pitch: f32,
    pub distance: f32,
    radius: f32,
    fit_distance: f32,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            target: Vec3::ZERO,
            yaw: 0.7,
            pitch: 0.45,
            distance: 5.0,
            radius: 1.0,
            fit_distance: 5.0,
        }
    }
}

impl Camera {
    pub fn eye(&self) -> Vec3 {
        let (sy, cy) = self.yaw.sin_cos();
        let (sp, cp) = self.pitch.sin_cos();
        self.target + Vec3::new(sy * cp, sp, cy * cp) * self.distance
    }

    pub fn view_proj(&self, aspect: f32) -> Mat4 {
        let view = glam::camera::rh::view::look_at_mat4(self.eye(), self.target, Vec3::Y);
        let near = (self.distance * 0.01).max(0.000_1);
        let far = self.distance + self.radius * 100.0;
        let proj = glam::camera::rh::proj::directx::perspective(FOV_Y, aspect, near, far);
        proj * view
    }

    /// Mouse drag in screen points.
    pub fn orbit(&mut self, dx: f32, dy: f32) {
        self.yaw -= dx * 0.008;
        self.pitch = (self.pitch + dy * 0.008).clamp(-PITCH_LIMIT, PITCH_LIMIT);
    }

    pub fn pan(&mut self, dx: f32, dy: f32, view_height: f32) {
        let forward = (self.target - self.eye()).normalize();
        let right = forward.cross(Vec3::Y).normalize();
        let up = right.cross(forward);
        let per_point = 2.0 * self.distance * (FOV_Y * 0.5).tan() / view_height.max(1.0);
        self.target += (up * dy - right * dx) * per_point;
    }

    /// Positive scroll moves closer.
    pub fn zoom(&mut self, scroll: f32) {
        self.distance = (self.distance * (-scroll * 0.002).exp())
            .clamp(self.radius * 0.05, self.radius * 50.0);
    }

    /// 1.0 right after fitting, larger when closer.
    pub fn magnification(&self) -> f32 {
        self.fit_distance / self.distance
    }

    /// Heading and tilt in whole degrees, for the status bar.
    pub fn angles(&self) -> (i32, i32) {
        let yaw = self.yaw.to_degrees().rem_euclid(360.0).round() as i32 % 360;
        (yaw, self.pitch.to_degrees().round() as i32)
    }

    /// Fit a bounding box in view, keeping the viewing angle.
    pub fn frame(&mut self, min: Vec3, max: Vec3, aspect: f32) {
        self.target = (min + max) * 0.5;
        self.radius = ((max - min).length() * 0.5).max(0.000_1);
        let half_y = FOV_Y * 0.5;
        let half_x = (half_y.tan() * aspect).atan();
        self.distance = self.radius / half_y.min(half_x).sin() * 1.35;
        self.fit_distance = self.distance;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_keeps_every_corner_on_screen() {
        for aspect in [0.5, 1.0, 2.5] {
            let (min, max) = (Vec3::new(-3.0, 0.0, -1.0), Vec3::new(5.0, 9.0, 2.0));
            let mut cam = Camera::default();
            cam.frame(min, max, aspect);
            let vp = cam.view_proj(aspect);
            for i in 0..8 {
                let c = Vec3::new(
                    if i & 1 == 0 { min.x } else { max.x },
                    if i & 2 == 0 { min.y } else { max.y },
                    if i & 4 == 0 { min.z } else { max.z },
                );
                let p = vp.project_point3(c);
                assert!(p.x.abs() <= 1.0 && p.y.abs() <= 1.0 && (0.0..=1.0).contains(&p.z), "{p}");
            }
        }
    }

    #[test]
    fn pitch_and_zoom_stay_in_limits() {
        let mut cam = Camera::default();
        cam.orbit(0.0, 100_000.0);
        assert!(cam.pitch <= PITCH_LIMIT);
        cam.zoom(1.0e9);
        assert!(cam.distance > 0.0);
        cam.zoom(-1.0e9);
        assert!(cam.distance.is_finite());
    }
}
