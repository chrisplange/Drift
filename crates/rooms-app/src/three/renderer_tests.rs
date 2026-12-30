//! The 3D view drawn for real (headless, through egui_kittest): a small room of boxes with a
//! doorway, from three poses and midway through a move. The pictures go to
//! `target/tmp/rooms/three_*.png` to be looked at; the checks here are of what must be where.

use eframe::egui::{self, Pos2, Rect, vec2};
use egui_kittest::Harness;
use glam::{DVec2, DVec3};
use rooms_model::{ItemId, Ref, RoomId, WallId};

use super::*;
use crate::three::camera::{Camera, Pose};
use crate::three::scene::{Mesh, Scene};

const W: f32 = 960.0;
const H: f32 = 600.0;

const WALL: [f32; 4] = [0.93, 0.92, 0.89, 1.0];
const FLOOR: [f32; 4] = [0.80, 0.75, 0.67, 1.0];
const WOOD: [f32; 4] = [0.66, 0.52, 0.38, 1.0];
const GLASS: [f32; 4] = [0.72, 0.82, 0.86, 0.55];

/// The room: 132 by 96 inches inside, 108 high, walls 4.5 thick, a doorway 36 by 84 in the
/// south wall, a vanity with a mirror over it on the north wall and a tall cabinet in the
/// north-east corner.
const ROOM: DVec3 = DVec3::new(132.0, 96.0, 108.0);
const T: f64 = 4.5;

/// A wall part to fade: its index, a point on its room face and the normal into the room.
struct Fading {
    part: usize,
    at: DVec3,
    inward: DVec3,
}

fn room() -> (Scene, Vec<Fading>) {
    let mut scene = Scene::new();
    let mut fading = Vec::new();
    let v = DVec3::new;
    scene.add_box(
        v(-T, -T, -1.0),
        v(ROOM.x + T, ROOM.y + T, 0.0),
        FLOOR,
        Some(Ref::Room(RoomId(1))),
    );
    let mut wall = |scene: &mut Scene, id: u32, a: DVec3, b: DVec3, inward: DVec3| {
        let part = scene.add_box(a, b, WALL, Some(Ref::Wall(WallId(id))));
        let mid = (a + b) * 0.5;
        fading.push(Fading {
            part,
            at: mid + inward * T * 0.5,
            inward,
        });
    };
    // North, east, west.
    wall(
        &mut scene,
        1,
        v(-T, ROOM.y, 0.0),
        v(ROOM.x + T, ROOM.y + T, ROOM.z),
        DVec3::NEG_Y,
    );
    wall(
        &mut scene,
        2,
        v(ROOM.x, 0.0, 0.0),
        v(ROOM.x + T, ROOM.y, ROOM.z),
        DVec3::NEG_X,
    );
    wall(
        &mut scene,
        3,
        v(-T, 0.0, 0.0),
        v(0.0, ROOM.y, ROOM.z),
        DVec3::X,
    );
    // South, in three pieces round the doorway (30 to 66 along, 84 high).
    wall(
        &mut scene,
        4,
        v(-T, -T, 0.0),
        v(30.0, 0.0, ROOM.z),
        DVec3::Y,
    );
    wall(
        &mut scene,
        4,
        v(66.0, -T, 0.0),
        v(ROOM.x + T, 0.0, ROOM.z),
        DVec3::Y,
    );
    wall(
        &mut scene,
        4,
        v(30.0, -T, 84.0),
        v(66.0, 0.0, ROOM.z),
        DVec3::Y,
    );
    // The vanity (counter on a cabinet), the mirror, the tall cabinet.
    let item = |n| Some(Ref::Item(ItemId(n)));
    scene.add_box(v(20.0, 74.0, 4.0), v(68.0, 96.0, 32.5), WOOD, item(1));
    scene.add_box(
        v(19.0, 73.0, 32.5),
        v(69.0, 96.0, 34.0),
        [0.90, 0.89, 0.87, 1.0],
        item(1),
    );
    scene.add_box(v(26.0, 95.0, 40.0), v(62.0, 96.0, 76.0), GLASS, item(2));
    scene.add_box(v(108.0, 72.0, 0.0), v(132.0, 96.0, 84.0), WOOD, item(3));
    (scene, fading)
}

struct App {
    renderer: Renderer,
    scene: Scene,
    fading: Vec<Fading>,
    camera: Camera,
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let state = cc
            .wgpu_render_state
            .as_ref()
            .expect("the harness renders with wgpu");
        let (scene, fading) = room();
        Self {
            renderer: Renderer::new(state),
            scene,
            fading,
            camera: Camera::new(plan()),
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let rect = ui.max_rect();
        self.camera.set_viewport(rect.size());
        for f in &self.fading {
            self.scene.parts[f.part].fade = self.camera.see_through(f.at, f.inward);
        }
        self.renderer
            .paint(ui.painter(), rect, &self.scene, &self.camera, 1.0);
    }
}

fn plan() -> Pose {
    Pose::plan(DVec2::new(ROOM.x * 0.5, ROOM.y * 0.5), 5.0)
}

/// Facing the north wall.
fn elevation() -> Pose {
    Pose::elevation(
        DVec3::new(ROOM.x * 0.5, ROOM.y * 0.5, ROOM.z * 0.5),
        90.0,
        4.6,
    )
}

fn three_quarter() -> Pose {
    Pose::three_quarter(DVec3::new(ROOM.x * 0.5, ROOM.y * 0.5, 30.0), 190.0, 58.0)
}

fn harness() -> Option<Harness<'static, App>> {
    if !crate::test_gpu::available() {
        return None;
    }
    let mut h = Harness::builder()
        .with_size([W, H])
        .wgpu_setup(crate::test_gpu::setup())
        .build_eframe(|cc| App::new(cc));
    h.step();
    Some(h)
}

struct Picture {
    image: Vec<[u8; 4]>,
    width: usize,
    height: usize,
}

impl Picture {
    fn at(&self, x: i32, y: i32) -> [f32; 3] {
        let x = x.clamp(0, self.width as i32 - 1) as usize;
        let y = y.clamp(0, self.height as i32 - 1) as usize;
        let p = self.image[y * self.width + x];
        [
            f32::from(p[0]) / 255.0,
            f32::from(p[1]) / 255.0,
            f32::from(p[2]) / 255.0,
        ]
    }

    fn luma(&self, x: i32, y: i32) -> f32 {
        let [r, g, b] = self.at(x, y);
        0.2126 * r + 0.7152 * g + 0.0722 * b
    }

    /// The darkest pixel within `r` of a point.
    fn darkest(&self, p: Pos2, r: i32) -> f32 {
        let (cx, cy) = (p.x.round() as i32, p.y.round() as i32);
        let mut best = 1.0f32;
        for y in cy - r..=cy + r {
            for x in cx - r..=cx + r {
                best = best.min(self.luma(x, y));
            }
        }
        best
    }

    fn pos(&self, p: Pos2) -> [f32; 3] {
        self.at(p.x.floor() as i32, p.y.floor() as i32)
    }
}

/// Draw the app as it stands and save the picture.
fn shoot(h: &mut Harness<'_, App>, name: &str) -> Picture {
    h.step();
    let image = h.render().expect("render");
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/tmp/rooms");
    std::fs::create_dir_all(&dir).expect("create target/tmp/rooms");
    let path = dir.join(name);
    image.save(&path).expect("save png");
    eprintln!("wrote {}", path.display());
    Picture {
        width: image.width() as usize,
        height: image.height() as usize,
        image: image.pixels().map(|p| p.0).collect(),
    }
}

fn view() -> Rect {
    Rect::from_min_size(egui::pos2(0.0, 0.0), vec2(W, H))
}

fn close(a: [f32; 3], b: [f32; 3], tolerance: f32) -> bool {
    a.iter().zip(b).all(|(a, b)| (a - b).abs() <= tolerance)
}

fn paper() -> [f32; 3] {
    Look::default().background
}

/// Wood is clearly redder than it is blue; walls, paper and floor are nearly grey.
fn is_wood(c: [f32; 3]) -> bool {
    c[0] - c[2] > 0.15
}

#[test]
fn the_plan_pose_draws_the_room_from_above_where_the_2d_view_would() {
    let Some(mut h) = harness() else { return };
    h.state_mut().camera.set(plan());
    let pic = shoot(&mut h, "three_plan.png");
    assert_eq!((pic.width, pic.height), (W as usize, H as usize));
    let camera = h.state().camera.clone();
    let at = |x: f64, y: f64, z: f64| camera.project(DVec3::new(x, y, z), view()).unwrap();

    // Paper outside, in the corners of the picture.
    for (x, y) in [
        (3, 3),
        (W as i32 - 4, 3),
        (3, H as i32 - 4),
        (W as i32 - 4, H as i32 - 4),
    ] {
        assert!(
            close(pic.at(x, y), paper(), 0.012),
            "corner {x},{y}: {:?}",
            pic.at(x, y)
        );
    }
    // The room is where a 2D view at 5 px to the inch has it: its inside corners 660 by 480
    // px about the middle.
    assert!((at(0.0, 0.0, 0.0) - egui::pos2(480.0 - 330.0, 300.0 + 240.0)).length() < 0.01);
    assert!((at(132.0, 96.0, 50.0) - egui::pos2(480.0 + 330.0, 300.0 - 240.0)).length() < 0.01);
    // The floor in the middle is floor-coloured, lit from above: no darker than its colour
    // by much, no brighter than it.
    let floor = pic.pos(at(60.0, 40.0, 0.0));
    assert!(
        floor[0] > floor[2] + 0.05 && floor[0] > 0.6 && floor[0] < 0.86,
        "floor {floor:?}"
    );
    // The cabinet's top, in the corner, is wood; the doorway shows floor between the wall's
    // pieces, and wall tops either side.
    assert!(is_wood(pic.pos(at(120.0, 84.0, 84.0))));
    let sill = pic.pos(at(48.0, -2.0, 0.0));
    let wall_top = pic.pos(at(15.0, -2.25, 108.0));
    assert!(
        wall_top[2] > 0.80 && !is_wood(wall_top),
        "wall top {wall_top:?}"
    );
    // (The header over the doorway is a piece of the same wall, seen from above too.)
    assert!(
        close(sill, wall_top, 0.03),
        "header {sill:?} against wall {wall_top:?}"
    );

    // Edges: the room's inside corner line along the west wall is dark and thin.
    let edge = at(0.0, 40.0, 108.0);
    assert!(
        pic.darkest(edge, 1) < 0.45,
        "no edge at {edge:?}: {}",
        pic.darkest(edge, 1)
    );
    // Three pixels into the floor there is no ink.
    assert!(pic.luma(edge.x as i32 + 4, edge.y as i32) > 0.6);
    // The outside edge of the wall, against the paper, is inked as well.
    let outer = at(-T, 40.0, 108.0);
    assert!(pic.darkest(outer, 1) < 0.45);
}

#[test]
fn the_elevation_pose_faces_the_wall_square_on_with_the_near_wall_gone() {
    let Some(mut h) = harness() else { return };
    h.state_mut().camera.set(elevation());
    let pic = shoot(&mut h, "three_elevation.png");
    let camera = h.state().camera.clone();
    let at = |x: f64, y: f64, z: f64| camera.project(DVec3::new(x, y, z), view()).unwrap();

    // The south wall (between the viewer and the room) is not drawn: the vanity's front,
    // which it would cover, is wood, and the far wall's face is wall.
    assert!(
        is_wood(pic.pos(at(44.0, 74.0, 18.0))),
        "{:?}",
        pic.pos(at(44.0, 74.0, 18.0))
    );
    assert!(is_wood(pic.pos(at(120.0, 72.0, 40.0))));
    let far_wall = pic.pos(at(88.0, 96.0, 60.0));
    assert!(
        far_wall[2] > 0.72 && !is_wood(far_wall),
        "far wall {far_wall:?}"
    );
    // Square-on: the vanity's front and back edges are one line, so its top edge is at one
    // height whatever its depth, where a 2D elevation has it: 34 inches above the floor.
    let (front, back) = (at(44.0, 73.0, 34.0), at(44.0, 96.0, 34.0));
    assert!((front - back).length() < 1e-3);
    assert!((front.y - (300.0 + (54.0 - 34.0) * 4.6)).abs() < 0.01);
    assert!(pic.darkest(front, 1) < 0.6, "no edge on the counter's top");
    // Paper above the ceiling line and below the floor.
    assert!(close(pic.pos(at(66.0, 0.0, 118.0)), paper(), 0.012));
    // The mirror is glassy: bluer than the wall round it.
    let mirror = pic.pos(at(44.0, 95.0, 58.0));
    assert!(
        mirror[2] > mirror[0] + 0.02,
        "mirror {mirror:?} against wall {far_wall:?}"
    );
    // And one even tint all over: its back lies in the wall's face without fighting it.
    let (lo, hi) = (at(30.0, 95.0, 72.0), at(58.0, 95.0, 44.0));
    for y in (lo.y as i32..hi.y as i32).step_by(3) {
        for x in (lo.x as i32..hi.x as i32).step_by(3) {
            assert!(
                close(pic.at(x, y), mirror, 0.012),
                "mirror uneven at {x},{y}"
            );
        }
    }
}

#[test]
fn the_three_quarter_pose_shows_depth_with_inked_antialiased_edges() {
    let Some(mut h) = harness() else { return };
    h.state_mut().camera.set(three_quarter());
    let pic = shoot(&mut h, "three_persp.png");
    let camera = h.state().camera.clone();
    let at = |x: f64, y: f64, z: f64| camera.project(DVec3::new(x, y, z), view()).unwrap();

    // The camera is outside the south-west corner: those walls have faded and what is in
    // the room shows.
    let s = &h.state().scene;
    let fades: Vec<f32> = h
        .state()
        .fading
        .iter()
        .map(|f| s.parts[f.part].fade)
        .collect();
    assert!(
        fades[0] == 1.0 && fades[1] == 1.0,
        "north and east stand: {fades:?}"
    );
    assert!(
        fades[2] < 0.2 && fades[3] < 0.2,
        "west and south fade: {fades:?}"
    );
    assert!(
        is_wood(pic.pos(at(44.0, 74.0, 18.0))),
        "{:?}",
        pic.pos(at(44.0, 74.0, 18.0))
    );
    assert!(is_wood(pic.pos(at(108.0, 84.0, 40.0))));

    // Readable depth: the cabinet's top and its two sides are three shades (the key light
    // is from the south-west and above).
    let top = pic.pos(at(120.0, 84.0, 84.0));
    let south = pic.pos(at(120.0, 72.0, 40.0));
    let west = pic.pos(at(108.0, 84.0, 40.0));
    assert!(is_wood(top) && is_wood(south) && is_wood(west));
    assert!(
        top[0] > south[0] + 0.015,
        "top {top:?} against south {south:?}"
    );
    assert!(
        south[0] > west[0] + 0.015,
        "south {south:?} against west {west:?}"
    );

    // Every edge of the cabinet facing the camera is inked along its whole length: no
    // z-fighting gaps.
    for (a, b) in [
        (DVec3::new(108.0, 72.0, 0.5), DVec3::new(108.0, 72.0, 84.0)),
        (DVec3::new(108.0, 72.0, 84.0), DVec3::new(131.0, 72.0, 84.0)),
        (DVec3::new(108.0, 72.0, 84.0), DVec3::new(108.0, 95.0, 84.0)),
    ] {
        for i in 1..40 {
            let p = a.lerp(b, f64::from(i) / 40.0);
            let px = camera.project(p, view()).unwrap();
            assert!(pic.darkest(px, 1) < 0.5, "gap in the edge at {p} ({px:?})");
        }
    }
    // Antialiased: across a slanted edge there are in-between pixels, not just ink and face.
    let (a, b) = (at(108.0, 72.0, 84.0), at(108.0, 96.0, 84.0));
    let mut levels = std::collections::BTreeSet::new();
    for i in 0..=60 {
        let p = a + (b - a) * (i as f32 / 60.0);
        for dy in -2..=2 {
            levels.insert((pic.luma(p.x as i32, p.y as i32 + dy) * 32.0) as i32);
        }
    }
    assert!(
        levels.len() >= 8,
        "only {} shades across a slanted edge",
        levels.len()
    );

    // Clicking what is drawn picks it: the cabinet through the faded wall, the floor.
    let scene = &h.state().scene;
    let pick = |x: f64, y: f64, z: f64| scene.pick(&camera.ray(at(x, y, z), view()));
    let (of, point, normal) = pick(120.0, 72.0, 40.0).unwrap();
    assert_eq!(of, Ref::Item(ItemId(3)));
    assert!((point - DVec3::new(120.0, 72.0, 40.0)).length() < 0.1);
    assert!((normal - DVec3::NEG_Y).length() < 1e-6);
    assert_eq!(pick(90.0, 30.0, 0.0).unwrap().0, Ref::Room(RoomId(1)));
    assert_eq!(pick(66.0, 96.0, 100.0).unwrap().0, Ref::Wall(WallId(1)));
}

#[test]
fn midway_through_a_move_the_view_is_between_the_two() {
    let Some(mut h) = harness() else { return };
    h.state_mut().camera.set(three_quarter());
    let from = shoot(&mut h, "three_move_0.png");
    h.state_mut().camera.go(elevation(), 0.7);
    // A fifth of the way in time: well into the turn, perspective still whole.
    assert!(h.state_mut().camera.tick(0.14));
    let turning = shoot(&mut h, "three_move_1_turning.png");
    // Late: facing the wall, the perspective draining out.
    assert!(h.state_mut().camera.tick(0.38));
    let fov = h.state().camera.rig().fov();
    assert!(fov > 1.0 && fov < 40.0, "fov {fov}");
    let flattening = shoot(&mut h, "three_move_2_flattening.png");
    assert!(!h.state_mut().camera.tick(0.2));
    let to = shoot(&mut h, "three_move_3.png");
    assert_eq!(h.state().camera.pose(), elevation());

    let differ = |a: &Picture, b: &Picture| {
        a.image.iter().zip(&b.image).filter(|(p, q)| p != q).count() as f32 / a.image.len() as f32
    };
    assert!(differ(&from, &turning) > 0.05);
    assert!(differ(&turning, &flattening) > 0.05);
    // The flattening frame is nearly the elevation already, but not it.
    let late = differ(&flattening, &to);
    assert!(late > 0.002 && late < differ(&turning, &to), "late {late}");
    // And the end of the move is the resting elevation, to the pixel.
    h.state_mut().camera.set(elevation());
    let rest = shoot(&mut h, "three_elevation_again.png");
    assert_eq!(differ(&to, &rest), 0.0);
}

#[test]
fn a_scene_that_changes_or_is_broken_is_drawn_without_complaint() {
    let Some(mut h) = harness() else { return };
    h.state_mut().camera.set(three_quarter());
    // Empty.
    h.state_mut().scene.clear();
    h.state_mut().fading.clear();
    let empty = shoot(&mut h, "three_empty.png");
    assert!(close(empty.at(480, 300), paper(), 0.012));
    // Broken meshes: indices out of range, no normals, NaN positions; a part with nothing.
    let scene = &mut h.state_mut().scene;
    scene.add(
        Mesh {
            positions: vec![
                [0.0; 3],
                [f32::NAN, 0.0, 0.0],
                [10.0, 0.0, 0.0],
                [0.0, 10.0, 0.0],
            ],
            normals: vec![],
            indices: vec![0, 1, 2, 0, 2, 3, 0, 2, 99, 7],
        },
        vec![[[0.0; 3], [f32::INFINITY, 0.0, 0.0]]],
        [0.5, 0.5, 0.5, 1.0],
        None,
    );
    scene.add(Mesh::default(), vec![], [f32::NAN; 4], None);
    scene.add_box(
        DVec3::new(40.0, 30.0, 0.0),
        DVec3::new(90.0, 70.0, 40.0),
        WOOD,
        None,
    );
    let pic = shoot(&mut h, "three_changed.png");
    let camera = h.state().camera.clone();
    let top = camera
        .project(DVec3::new(65.0, 50.0, 40.0), view())
        .unwrap();
    assert!(
        is_wood(pic.pos(top)),
        "the new box is drawn: {:?}",
        pic.pos(top)
    );
    // Many parts (more than the first buffer holds), then a resize.
    let scene = &mut h.state_mut().scene;
    for i in 0..150 {
        let x = f64::from(i % 15) * 9.0;
        let y = f64::from(i / 15) * 9.0;
        scene.add_box(
            DVec3::new(x, y, 40.0),
            DVec3::new(x + 6.0, y + 6.0, 46.0),
            WALL,
            None,
        );
    }
    h.set_size(vec2(500.0, 400.0));
    let pic = shoot(&mut h, "three_many.png");
    assert_eq!((pic.width, pic.height), (500, 400));
}

#[path = "renderer_review_tests.rs"]
mod review;
