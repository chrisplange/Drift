//! The one camera of the 3D view.
//!
//! A [`Pose`] is somewhere the camera rests: square-on and flat (a plan from above, an
//! elevation facing a wall), drawn exactly as a 2D view of the same centre and zoom draws it,
//! or in perspective, orbiting a target with z up. [`Camera::go`] moves between poses with
//! the app's one easing curve. Between a flat pose and a perspective one the field of view
//! and the distance change together (a dolly zoom), so what is at the target keeps its size
//! on screen while the perspective drains out of the picture or comes into it.
//!
//! Angles are degrees. Yaw is the way the camera looks in plan, counter-clockwise from +x
//! (an elevation's `dir`); pitch is how far it looks down (0 level, 90 straight down).
//! Screen positions and sizes are egui points.

use eframe::egui::{Pos2, Rect, Vec2};
use glam::{DMat4, DVec2, DVec3, DVec4, Mat4};

use super::scene::Ray;

/// The field of view (vertical, degrees) of an ordinary perspective pose.
pub const FOV: f64 = 45.0;
/// How far down the three-quarter view looks.
pub const THREE_QUARTER_PITCH: f64 = 35.0;
/// The share of a move between flat and perspective, at its flat end, over which the
/// perspective drains away (300 ms of 700).
pub const FLATTEN_SHARE: f64 = 3.0 / 7.0;
/// Free orbit keeps the pitch between these: never under the floor, never over the top.
pub const PITCH_RANGE: (f64, f64) = (0.0, 90.0);
/// Degrees turned for each point dragged.
pub const ORBIT_DEG_PER_POINT: f64 = 0.3;

const PX_PER_INCH_RANGE: (f64, f64) = (0.02, 2000.0);
/// How near and how far zooming takes a perspective pose.
const DISTANCE_RANGE: (f64, f64) = (4.0, 50_000.0);
/// The distances a perspective pose may have at all: wide enough to match any flat pose.
const DISTANCE_LIMITS: (f64, f64) = (1e-3, 1e9);
const FOV_RANGE: (f64, f64) = (1.0, 120.0);

/// Somewhere the camera rests.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pose {
    /// Square-on, no perspective. `center` is the model point at the middle of the view,
    /// `right` and `up` the model directions of screen right and screen up, and a model inch
    /// is `px_per_inch` points: a point `p` is drawn `(p - center) · right * px_per_inch`
    /// right of the middle and `(p - center) · up * px_per_inch` above it, wherever it is
    /// along the line of sight. Everything along the line of sight is seen, the nearest in
    /// front.
    Flat {
        center: DVec3,
        right: DVec3,
        up: DVec3,
        px_per_inch: f64,
    },
    /// In perspective, `distance` inches from `target`, with a vertical field of view of
    /// `fov` degrees.
    Persp {
        target: DVec3,
        yaw: f64,
        pitch: f64,
        distance: f64,
        fov: f64,
    },
}

impl Pose {
    /// The plan: looking straight down, north up, as a 2D view centred on `center` shows it.
    pub fn plan(center: DVec2, px_per_inch: f64) -> Self {
        Self::Flat {
            center: center.extend(0.0),
            right: DVec3::X,
            up: DVec3::Y,
            px_per_inch,
        }
    }

    /// An elevation looking along `dir` degrees (counter-clockwise from +x, as
    /// `rooms_model::derive::Elevation::dir`), with the model point `center` at the middle.
    pub fn elevation(center: DVec3, dir: f64, px_per_inch: f64) -> Self {
        let (sin, cos) = dir.to_radians().sin_cos();
        Self::Flat {
            center,
            right: DVec3::new(sin, -cos, 0.0),
            up: DVec3::Z,
            px_per_inch,
        }
    }

    /// The elevation a 2D view of the model's drawing of it shows: `origin` and `dir` are
    /// the `rooms_model::derive::Elevation`'s, and `view_center` is the 2D view's centre in
    /// the drawing's own (u, z).
    pub fn elevation_at(origin: DVec2, dir: f64, view_center: DVec2, px_per_inch: f64) -> Self {
        let (sin, cos) = dir.to_radians().sin_cos();
        let right = DVec2::new(sin, -cos);
        Self::elevation(
            (origin + right * view_center.x).extend(view_center.y),
            dir,
            px_per_inch,
        )
    }

    /// The three-quarter view of something `size` inches across about `target`, looking along
    /// `yaw`, with room round it.
    pub fn three_quarter(target: DVec3, size: f64, yaw: f64) -> Self {
        let half = (size.abs() * 0.5).max(1.0) * 1.35;
        Self::Persp {
            target,
            yaw,
            pitch: THREE_QUARTER_PITCH,
            distance: half / (FOV * 0.5).to_radians().tan(),
            fov: FOV,
        }
    }

    /// A perspective pose about the same point that shows what is there at the same size as
    /// this pose does in a view `height` points high, looking along `yaw` and `pitch`.
    pub fn persp_matching(&self, height: f64, yaw: f64, pitch: f64, fov: f64) -> Self {
        let look = Look::of(self, height);
        let fov = clamp(fov, FOV_RANGE);
        Self::Persp {
            target: look.target,
            yaw,
            pitch,
            distance: look.half_height / (fov * 0.5).to_radians().tan(),
            fov,
        }
    }

    /// The flat pose looking the same way at the same point, showing what is there at the
    /// same size in a view `height` points high.
    pub fn flat_matching(&self, height: f64) -> Self {
        let look = Look::of(self, height);
        let rig = look.rig();
        Self::Flat {
            center: look.target,
            right: rig.right,
            up: rig.up,
            px_per_inch: height.max(1.0) / (2.0 * look.half_height),
        }
    }

    /// The model point at the middle of the view.
    pub fn target(&self) -> DVec3 {
        match *self {
            Self::Flat { center, .. } => center,
            Self::Persp { target, .. } => target,
        }
    }

    pub fn is_flat(&self) -> bool {
        matches!(self, Self::Flat { .. })
    }

    /// The pose with anything unusable (not finite, zero, out of range) put right, so that
    /// nothing downstream divides by nothing.
    fn sane(self) -> Self {
        let finite = |v: DVec3, or: DVec3| if v.is_finite() { v } else { or };
        let num = |v: f64, or: f64| if v.is_finite() { v } else { or };
        match self {
            Self::Flat {
                center,
                right,
                up,
                px_per_inch,
            } => {
                let mut right = finite(right, DVec3::X).normalize_or_zero();
                if right == DVec3::ZERO {
                    right = DVec3::X;
                }
                // `up` square to `right`; if it was along it, any direction that is.
                let mut up = finite(up, DVec3::Y);
                up = (up - right * up.dot(right)).normalize_or_zero();
                if up == DVec3::ZERO {
                    up = right.cross(DVec3::Z).normalize_or_zero();
                    if up == DVec3::ZERO {
                        up = DVec3::Y;
                    }
                }
                Self::Flat {
                    center: finite(center, DVec3::ZERO),
                    right,
                    up,
                    px_per_inch: clamp(num(px_per_inch, 1.0), PX_PER_INCH_RANGE),
                }
            }
            Self::Persp {
                target,
                yaw,
                pitch,
                distance,
                fov,
            } => Self::Persp {
                target: finite(target, DVec3::ZERO),
                yaw: num(yaw, 90.0),
                pitch: num(pitch, THREE_QUARTER_PITCH).clamp(-90.0, 90.0),
                distance: clamp(num(distance, 100.0), DISTANCE_LIMITS),
                fov: clamp(num(fov, FOV), FOV_RANGE),
            },
        }
    }
}

fn clamp(v: f64, (lo, hi): (f64, f64)) -> f64 {
    v.clamp(lo, hi)
}

/// A way of looking with no roll, as numbers that can be blended: what both kinds of pose
/// come down to.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Look {
    target: DVec3,
    yaw: f64,
    pitch: f64,
    /// Half the height, in inches, of what the view shows at the target.
    half_height: f64,
    /// The tangent of half the field of view: 0 is flat.
    tan_half_fov: f64,
}

impl Look {
    fn of(pose: &Pose, height: f64) -> Self {
        match pose.sane() {
            Pose::Flat {
                center,
                right,
                up,
                px_per_inch,
            } => {
                let forward = up.cross(right);
                // With no roll `right` is level and says the yaw on its own, also looking
                // straight down, where the line of sight doesn't.
                let yaw = if right.truncate().length() > 1e-9 {
                    right.x.atan2(-right.y).to_degrees()
                } else {
                    forward.y.atan2(forward.x).to_degrees()
                };
                Self {
                    target: center,
                    yaw,
                    pitch: (-forward.z).clamp(-1.0, 1.0).asin().to_degrees(),
                    half_height: height.max(1.0) / (2.0 * px_per_inch),
                    tan_half_fov: 0.0,
                }
            }
            Pose::Persp {
                target,
                yaw,
                pitch,
                distance,
                fov,
            } => {
                let tan = (fov * 0.5).to_radians().tan();
                Self {
                    target,
                    yaw,
                    pitch,
                    half_height: distance * tan,
                    tan_half_fov: tan,
                }
            }
        }
    }

    fn pose(&self, height: f64) -> Pose {
        if self.tan_half_fov < 1e-9 {
            let rig = self.rig();
            Pose::Flat {
                center: self.target,
                right: rig.right,
                up: rig.up,
                px_per_inch: height.max(1.0) / (2.0 * self.half_height),
            }
        } else {
            Pose::Persp {
                target: self.target,
                yaw: self.yaw,
                pitch: self.pitch,
                distance: self.half_height / self.tan_half_fov,
                fov: 2.0 * self.tan_half_fov.atan().to_degrees(),
            }
        }
    }

    fn rig(&self) -> Rig {
        let (sy, cy) = self.yaw.to_radians().sin_cos();
        let (sp, cp) = self.pitch.to_radians().sin_cos();
        let forward = DVec3::new(cy * cp, sy * cp, -sp);
        let right = DVec3::new(sy, -cy, 0.0);
        Rig {
            target: self.target,
            right,
            up: right.cross(forward),
            forward,
            half_height: self.half_height,
            inv_distance: self.tan_half_fov / self.half_height,
        }
    }
}

/// The camera at one moment: where it looks, which way round, and how much perspective.
///
/// A point `p` has `x = (p - target) · right`, `y = (p - target) · up` and a depth
/// `z = (p - target) · forward` past the target. It is drawn at `x / (1 + z / distance)`,
/// `y / (1 + z / distance)` on a screen whose half height is `half_height` inches: with
/// `inv_distance` 0 that is a flat (orthographic) view, and it becomes one smoothly.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rig {
    pub target: DVec3,
    pub right: DVec3,
    pub up: DVec3,
    pub forward: DVec3,
    /// Half the height, in inches, of what the view shows at the target.
    pub half_height: f64,
    /// One over the eye's distance from the target; 0 for a flat view.
    pub inv_distance: f64,
}

impl Rig {
    fn of(pose: &Pose, height: f64) -> Self {
        match pose.sane() {
            // (Its own axes, so a flat pose with a roll is still shown as given.)
            Pose::Flat {
                center,
                right,
                up,
                px_per_inch,
            } => Self {
                target: center,
                right,
                up,
                forward: up.cross(right),
                half_height: height.max(1.0) / (2.0 * px_per_inch),
                inv_distance: 0.0,
            },
            persp => Look::of(&persp, height).rig(),
        }
    }

    /// Where the eye is; `None` for a flat view, which looks from infinitely far.
    pub fn eye(&self) -> Option<DVec3> {
        (self.inv_distance > 1e-12).then(|| self.target - self.forward / self.inv_distance)
    }

    /// The unit direction from `p` to the eye.
    pub fn to_eye(&self, p: DVec3) -> DVec3 {
        (self.inv_distance * (self.target - p) - self.forward).normalize_or(-self.forward)
    }

    /// The vertical field of view, degrees (0 when flat).
    pub fn fov(&self) -> f64 {
        2.0 * (self.inv_distance * self.half_height).atan().to_degrees()
    }

    /// Model inches to a point of the screen, at the target's depth.
    pub fn inches_per_point(&self, height: f64) -> f64 {
        2.0 * self.half_height / height.max(1.0)
    }

    /// The matrix from model inches to clip space (x right, y up, depth 0 near to 1 far),
    /// showing depths `near` to `far` past the target.
    pub fn view_proj(&self, aspect: f64, near: f64, far: f64) -> DMat4 {
        let aspect = if aspect.is_finite() && aspect > 1e-6 {
            aspect
        } else {
            1.0
        };
        let k = self.inv_distance;
        let far = far.max(near + 1e-3);
        let a = (1.0 + k * far) / (far - near);
        let b = -a * near;
        let row = |axis: DVec3, scale: f64, add: f64| {
            (axis * scale).extend(-self.target.dot(axis) * scale + add)
        };
        let rows = DMat4::from_cols(
            row(self.right, 1.0 / (self.half_height * aspect), 0.0),
            row(self.up, 1.0 / self.half_height, 0.0),
            row(self.forward, a, b),
            row(self.forward, k, 1.0),
        );
        rows.transpose()
    }

    /// The depths past the target, nearest and farthest, that a view of everything within
    /// `radius` of `center` has to show. In perspective the near one stops short of the eye.
    pub fn depth_range(&self, center: DVec3, radius: f64) -> (f64, f64) {
        let mid = (center - self.target).dot(self.forward);
        let radius = radius.abs().max(1.0);
        let (mut near, far) = (mid - radius, mid + radius);
        if self.inv_distance > 1e-12 {
            let distance = 1.0 / self.inv_distance;
            near = near.max(-distance + (distance * 0.02).clamp(1.0, 24.0));
        }
        (near, far.max(near + 1.0))
    }
}

/// 0 to 1 for 0 to 1, level at both ends.
fn smooth(t: f64) -> f64 {
    let t = if t.is_nan() { 0.0 } else { t.clamp(0.0, 1.0) };
    t * t * (3.0 - 2.0 * t)
}

/// The app's one easing curve, cubic-bezier(.2, .8, .2, 1): progress 0 to 1 for time 0 to 1.
pub fn ease(t: f64) -> f64 {
    const X1: f64 = 0.2;
    const Y1: f64 = 0.8;
    const X2: f64 = 0.2;
    const Y2: f64 = 1.0;
    if t.is_nan() || t <= 0.0 {
        return 0.0;
    }
    if t >= 1.0 {
        return 1.0;
    }
    let bezier = |s: f64, p1: f64, p2: f64| {
        let r = 1.0 - s;
        3.0 * r * r * s * p1 + 3.0 * r * s * s * p2 + s * s * s
    };
    // x(s) rises all the way, so halving finds the s whose x is t.
    let (mut lo, mut hi) = (0.0f64, 1.0f64);
    for _ in 0..48 {
        let mid = 0.5 * (lo + hi);
        if bezier(mid, X1, X2) < t {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    bezier(0.5 * (lo + hi), Y1, Y2)
}

/// `to - from` in degrees, the short way round: within ±180.
pub fn short_turn(from: f64, to: f64) -> f64 {
    (to - from + 180.0).rem_euclid(360.0) - 180.0
}

/// Where a move began.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Start {
    /// At rest in a pose.
    Pose(Pose),
    /// Part-way through another move: how it looked then, in a view `height` points high.
    /// (Not a pose: late in a flatten the field of view is under any pose's smallest.)
    Look { look: Look, height: f64 },
}

impl Start {
    fn look(&self, height: f64) -> Look {
        match *self {
            Self::Pose(pose) => Look::of(&pose, height),
            Self::Look { look, height: then } => {
                let mut look = look;
                // A flat view's zoom is in points: it shows more in a taller view.
                if look.tan_half_fov == 0.0 {
                    look.half_height *= height.max(1.0) / then.max(1.0);
                }
                look
            }
        }
    }

    fn is_flat(&self) -> bool {
        match self {
            Self::Pose(pose) => pose.is_flat(),
            Self::Look { look, .. } => look.tan_half_fov == 0.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Motion {
    from: Start,
    elapsed: f64,
    seconds: f64,
}

/// The camera: a pose, or on its way to one.
#[derive(Clone, Debug, PartialEq)]
pub struct Camera {
    /// Where it rests, or is going.
    pose: Pose,
    motion: Option<Motion>,
    /// The size of the view on screen, points.
    viewport: Vec2,
    /// The ball round everything to be seen (centre, radius): the depths drawn.
    reach: Option<(DVec3, f64)>,
    /// The section cut of an elevation: a point on it and the way the elevation looks.
    cut: Option<(DVec3, DVec3)>,
}

impl Default for Camera {
    fn default() -> Self {
        Self::new(Pose::plan(DVec2::ZERO, 2.0))
    }
}

impl Camera {
    pub fn new(pose: Pose) -> Self {
        Self {
            pose: pose.sane(),
            motion: None,
            viewport: Vec2::new(1600.0, 900.0),
            reach: None,
            cut: None,
        }
    }

    /// The pose it rests in, or is on its way to.
    pub fn pose(&self) -> Pose {
        self.pose
    }

    /// How it looks right now as a pose: mid-move, wherever the move has got to.
    pub fn current(&self) -> Pose {
        match &self.motion {
            None => self.pose,
            Some(_) => self.look().pose(self.height()),
        }
    }

    pub fn moving(&self) -> bool {
        self.motion.is_some()
    }

    /// How far through its move it is in time, 0 to 1 (1 at rest).
    pub fn progress(&self) -> f64 {
        self.motion
            .as_ref()
            .map_or(1.0, |m| (m.elapsed / m.seconds).clamp(0.0, 1.0))
    }

    /// Whether the view is flat right now (no perspective at all), at rest or turning from
    /// one flat pose to another: when a 2D drawing laid over it lines up.
    pub fn is_flat(&self) -> bool {
        self.rig().inv_distance == 0.0
    }

    /// The size of the rect the view fills, points. Set it every frame before asking for
    /// [`Camera::view_proj`], [`Camera::rig`] or [`Camera::see_through`]: a flat pose's zoom
    /// is in points, so what it shows depends on the view's height.
    pub fn set_viewport(&mut self, size: Vec2) {
        if size.x.is_finite() && size.y.is_finite() && size.x >= 1.0 && size.y >= 1.0 {
            self.viewport = size;
        }
    }

    pub fn viewport(&self) -> Vec2 {
        self.viewport
    }

    /// Everything to be seen is within `radius` inches of `center`: sets the depths drawn.
    /// (Without it, 3000 inches either side of the target.)
    pub fn set_reach(&mut self, center: DVec3, radius: f64) {
        if center.is_finite() && radius.is_finite() {
            self.reach = Some((center, radius.abs()));
        }
    }

    /// Cut the model for an elevation: with the camera flat and looking along `look` (a
    /// plan direction, as `rooms_model::derive::Elevation::look`), nothing nearer than the
    /// plane through `at` square to `look` is drawn or picked, so the room is seen with its
    /// near wall, and whatever stands in front of that, sliced away. Give a point on the
    /// near side of the room (the elevation's `origin`). The cut comes in as a move
    /// flattens and squares up, and goes as it leaves; in an ordinary perspective view, a
    /// plan or another elevation it does nothing, so it can stay set. `None` for no cut.
    pub fn set_cut(&mut self, cut: Option<(DVec3, DVec2)>) {
        self.cut = cut.and_then(|(at, look)| {
            let look = look.extend(0.0).normalize_or_zero();
            (at.is_finite() && look != DVec3::ZERO).then_some((at, look))
        });
    }

    /// How much the cut is in force for this view, 0 to 1, and its depth past the target.
    fn cut_in(&self, rig: &Rig) -> Option<(f64, f64)> {
        let (at, look) = self.cut?;
        // Square-on within a degree: all of it; a dozen degrees off: none.
        let square = smooth((rig.forward.dot(look) - 0.978) / (0.99985 - 0.978));
        // Flat: all of it; at an ordinary field of view: none.
        let persp = (rig.fov() / FOV).clamp(0.0, 1.0);
        let weight = square * (1.0 - persp * persp);
        (weight > 0.0).then(|| (weight, (at - rig.target).dot(rig.forward)))
    }

    /// The depths past the target, nearest and farthest, to draw of a model that is all
    /// within `radius` of `center`: [`Rig::depth_range`], with the near one brought up to
    /// the cut ([`Camera::set_cut`]) when that is in force.
    pub fn depth_range(&self, rig: &Rig, center: DVec3, radius: f64) -> (f64, f64) {
        let (mut near, far) = rig.depth_range(center, radius);
        if let Some((weight, cut)) = self.cut_in(rig)
            && cut > near
        {
            near += (cut - near) * weight;
        }
        (near, far.max(near + 1.0))
    }

    /// Be at `pose` now.
    pub fn set(&mut self, pose: Pose) {
        self.pose = pose.sane();
        self.motion = None;
    }

    /// Move to `to` over `seconds`, from however it looks now (a move under way is taken
    /// over where it has got to). Yaw goes the short way round.
    pub fn go(&mut self, to: Pose, seconds: f64) {
        if !seconds.is_finite() || seconds <= 0.0 {
            self.set(to);
            return;
        }
        let from = match &self.motion {
            None => Start::Pose(self.pose),
            Some(_) => Start::Look {
                look: self.look(),
                height: self.height(),
            },
        };
        self.pose = to.sane();
        self.motion = Some(Motion {
            from,
            elapsed: 0.0,
            seconds,
        });
    }

    /// Advance a move by `dt` seconds. True while it is still moving (ask for another frame).
    pub fn tick(&mut self, dt: f64) -> bool {
        if let Some(m) = &mut self.motion {
            if dt > 0.0 {
                m.elapsed += dt;
            }
            if m.elapsed >= m.seconds {
                self.motion = None;
            }
        }
        self.motion.is_some()
    }

    fn height(&self) -> f64 {
        f64::from(self.viewport.y)
    }

    fn look(&self) -> Look {
        self.look_in(self.height())
    }

    /// How it looks now, in a view `height` points high.
    fn look_in(&self, height: f64) -> Look {
        let to = Look::of(&self.pose, height);
        let Some(m) = &self.motion else {
            return to;
        };
        let from = m.from.look(height);
        let time = (m.elapsed / m.seconds).clamp(0.0, 1.0);
        let e = ease(time);
        let lerp = |a: f64, b: f64| a + (b - a) * e;
        // The perspective comes and goes at the flat end of the move only, so the turn is
        // seen in perspective and the last of it is a straight flatten.
        let tan = match (m.from.is_flat(), self.pose.is_flat()) {
            (true, true) => 0.0,
            (false, false) => lerp(from.tan_half_fov, to.tan_half_fov),
            (false, true) => {
                let u = ease((time - (1.0 - FLATTEN_SHARE)) / FLATTEN_SHARE);
                from.tan_half_fov * (1.0 - u)
            }
            (true, false) => to.tan_half_fov * ease(time / FLATTEN_SHARE),
        };
        Look {
            target: from.target.lerp(to.target, e),
            yaw: from.yaw + short_turn(from.yaw, to.yaw) * e,
            pitch: lerp(from.pitch, to.pitch),
            // (Sizes blend by ratio, so a zoom is even all the way.)
            half_height: (lerp(from.half_height.ln(), to.half_height.ln())).exp(),
            tan_half_fov: tan,
        }
    }

    /// The camera right now, in the viewport last set.
    pub fn rig(&self) -> Rig {
        self.rig_in(self.height())
    }

    /// The camera right now, in a view `height` points high.
    pub fn rig_in(&self, height: f64) -> Rig {
        match &self.motion {
            None => Rig::of(&self.pose, height),
            Some(_) => self.look_in(height).rig(),
        }
    }

    fn depths(&self, rig: &Rig) -> (f64, f64) {
        let (center, radius) = self.reach.unwrap_or((rig.target, 3000.0));
        self.depth_range(rig, center, radius)
    }

    /// Model inches to clip space for a view of this aspect (width over height) and the
    /// height last given to [`Camera::set_viewport`].
    pub fn view_proj(&self, aspect: f32) -> Mat4 {
        let rig = self.rig();
        let (near, far) = self.depths(&rig);
        rig.view_proj(f64::from(aspect), near, far).as_mat4()
    }

    /// [`Camera::view_proj`] for a view of this size (points), in full precision.
    pub fn view_proj_in(&self, size: Vec2) -> DMat4 {
        let rig = self.rig_in(f64::from(size.y));
        let (near, far) = self.depths(&rig);
        rig.view_proj(f64::from(size.x) / f64::from(size.y).max(1.0), near, far)
    }

    /// Where a model point is on screen when the view fills `rect`; `None` behind the eye.
    pub fn project(&self, p: DVec3, rect: Rect) -> Option<Pos2> {
        clip_to_screen(self.view_proj_in(rect.size()) * p.extend(1.0), rect).map(|(pos, _)| pos)
    }

    /// `pos` on screen as (x, y) inches on the plane through the target facing the camera.
    fn on_target_plane(rig: &Rig, pos: Pos2, rect: Rect) -> DVec2 {
        let c = rect.center();
        let per_point = rig.inches_per_point(f64::from(rect.height()));
        DVec2::new(f64::from(pos.x - c.x), -f64::from(pos.y - c.y)) * per_point
    }

    /// The ray into the model under `pos` when the view fills `rect`. In perspective it
    /// starts at the eye; in a flat view, well back from everything.
    pub fn ray(&self, pos: Pos2, rect: Rect) -> Ray {
        let rig = self.rig_in(f64::from(rect.height()));
        let at = Self::on_target_plane(&rig, pos, rect);
        let across = rig.right * at.x + rig.up * at.y;
        let dir = rig.forward + across * rig.inv_distance;
        let back = match self.reach {
            Some((center, radius)) => (center - rig.target).length() + radius + 1.0,
            None => 1.0e5,
        };
        let back = if rig.inv_distance > 1e-12 {
            1.0 / rig.inv_distance
        } else {
            // (What the cut of an elevation takes away can't be picked either.)
            match self.cut_in(&rig) {
                Some((weight, cut)) if weight >= 1.0 => back.min(-cut),
                _ => back,
            }
        };
        Ray {
            origin: rig.target + across - dir * back,
            dir: dir.normalize_or(rig.forward),
        }
    }

    /// How solid to draw a wall face at `at` whose normal into its room is `inward`: 1 when
    /// the camera sees the face from the room's side, falling to 0 as the wall comes between
    /// the camera and its room. (A ceiling's normal is down: gone from above.)
    pub fn see_through(&self, at: DVec3, inward: DVec3) -> f32 {
        let facing = self.rig().to_eye(at).dot(inward.normalize_or_zero());
        let t = (facing / 0.3 + 1.0).clamp(0.0, 1.0);
        (t * t * (3.0 - 2.0 * t)) as f32
    }

    /// The pose gestures change: where it rests or is going.
    fn dest(&mut self) -> &mut Pose {
        &mut self.pose
    }

    /// Orbit about the target by a drag of `delta` points: the model turns with the hand,
    /// z stays up, and the pitch stops at level and at straight down. From a flat pose this
    /// first lets the perspective back in (a short move), then turns.
    pub fn orbit(&mut self, delta: Vec2) {
        let height = self.height();
        if self.pose.is_flat() {
            let look = Look::of(&self.pose, height);
            let to = self.pose.persp_matching(height, look.yaw, look.pitch, FOV);
            self.go(to, 0.3);
        }
        if let Pose::Persp { yaw, pitch, .. } = self.dest() {
            *yaw = (*yaw - f64::from(delta.x) * ORBIT_DEG_PER_POINT).rem_euclid(360.0);
            *pitch = clamp(
                *pitch + f64::from(delta.y) * ORBIT_DEG_PER_POINT,
                PITCH_RANGE,
            );
        }
    }

    /// Slide the view by a drag of `delta` points: what was under the hand (at the target's
    /// depth) stays under it.
    pub fn pan(&mut self, delta: Vec2) {
        let height = self.height();
        let rig = Rig::of(&self.pose, height);
        let per_point = rig.inches_per_point(height);
        let shift = (rig.up * f64::from(delta.y) - rig.right * f64::from(delta.x)) * per_point;
        match self.dest() {
            Pose::Flat { center, .. } => *center += shift,
            Pose::Persp { target, .. } => *target += shift,
        }
    }

    /// Zoom by `factor` (above 1: closer) keeping what is under `cursor` (at the target's
    /// depth) where it is, in a view filling `rect`.
    pub fn zoom(&mut self, factor: f64, cursor: Pos2, rect: Rect) {
        if !(factor.is_finite() && factor > 0.0) {
            return;
        }
        let rig = Rig::of(&self.pose, f64::from(rect.height()));
        let at = Self::on_target_plane(&rig, cursor, rect);
        let under = rig.right * at.x + rig.up * at.y;
        // The factor really applied, after the limits.
        let applied = match self.dest() {
            Pose::Flat { px_per_inch, .. } => {
                let new = clamp(*px_per_inch * factor, PX_PER_INCH_RANGE);
                let applied = new / *px_per_inch;
                *px_per_inch = new;
                applied
            }
            Pose::Persp { distance, .. } => {
                // (A pose already past a limit isn't pulled back by zooming the other way.)
                let limits = (
                    DISTANCE_RANGE.0.min(*distance),
                    DISTANCE_RANGE.1.max(*distance),
                );
                let new = clamp(*distance / factor, limits);
                let applied = *distance / new;
                *distance = new;
                applied
            }
        };
        let shift = under * (1.0 - 1.0 / applied);
        match self.dest() {
            Pose::Flat { center, .. } => *center += shift,
            Pose::Persp { target, .. } => *target += shift,
        }
    }
}

/// A clip-space point as (x, y) points in `rect` and its depth (0 near, 1 far).
pub fn clip_to_screen(clip: DVec4, rect: Rect) -> Option<(Pos2, f64)> {
    if clip.w.is_nan() || clip.w <= 1e-9 {
        return None;
    }
    let c = rect.center();
    Some((
        Pos2::new(
            (f64::from(c.x) + clip.x / clip.w * f64::from(rect.width()) * 0.5) as f32,
            (f64::from(c.y) - clip.y / clip.w * f64::from(rect.height()) * 0.5) as f32,
        ),
        clip.z / clip.w,
    ))
}

#[cfg(test)]
#[path = "camera_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "camera_review_tests.rs"]
mod review_tests;
