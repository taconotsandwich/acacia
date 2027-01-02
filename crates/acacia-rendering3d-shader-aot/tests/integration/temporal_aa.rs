//! A Camera3D drawn with temporal anti-aliasing resolves each frame of its
//! view against the view's history: a still edge settles on the share of
//! each pixel it covers and holds there, the history follows the image as
//! an object or the camera moves, and a change of exposure rescales it.
//! Immediate primitives draw without the jitter, and the resolve takes the
//! pixels they cover from the current frame.

use acacia_app::App;
use acacia_core::engine::{ToGlam, ToScript};
use acacia_core::{AssetId, Color};
use acacia_ecs::{Entity, MutRef, WorldTransform3D};
use acacia_gizmos::{GizmoDepthMode, Gizmos3D};
use acacia_gpu::GpuDevice;
use acacia_material::{Material, MaterialStore, PbrMaterial, UnlitMaterial};
use acacia_mesh::primitives::cube_mesh;
use acacia_post::AcaciaTemporalAntiAliasingFeature;
use acacia_render::camera::ExposureMode;
use acacia_render::jitter::jitter_phase_count;
use acacia_render::{AcaciaRenderer, FrameTarget, RenderTargetSettings};
use acacia_render3d::{Camera3D, MaterialId, MeshFilter, MeshRenderer};
use glam::{Quat, Vec3};

use crate::scene_fixture::{composed_mixed_app, look_orthographically, render};
use acacia_shader_test_support::{SIZE, loaded};

/// The samples per pixel and the render scales each check draws at.
const CONFIGS: [(u32, f32); 4] = [(1, 1.0), (4, 1.0), (1, 0.5), (4, 0.5)];

/// Where the left edge of the blue quad falls, in pixels from the game
/// view's left: a third of the way into column 20, so the quad covers the
/// centre of column 20 in only some of the jitter's phases.
const EDGE: f32 = 20.3;
/// The column the edge falls in.
const EDGE_COLUMN: u32 = 20;
/// The row the checks read. The quads cover every row.
const ROW: u32 = 32;
/// Columns far from the edge: the red left of it and the blue right of it.
const RED_COLUMN: u32 = 4;
const BLUE_COLUMN: u32 = 56;

/// The frames a view is drawn for to settle its history: what is left of
/// the first frame after them, 0.9^40, is under 2%.
const SETTLE: usize = 40;
/// How far the image moves each frame, in pixels: a whole render pixel at
/// half scale too, so the history it reads lies on texel centres.
const STEP: u32 = 2;
/// The frames the image moves for.
const MOVES: u32 = 6;
/// How many columns left of the edge's column the pixels the quad leaves
/// are the clear's red again: past the 3x3 the resolve reads, and past the
/// filtering of a half-scale view up to the output.
const TRAIL: u32 = 4;

/// The most a pixel of a settled view changes from one frame to the next,
/// in linear display colour. A jittered view without a history flips the
/// edge's pixel between red and blue.
const STEADY: f32 = 0.08;
/// The most the edge's pixel strays from its settled colour while the image
/// moves, or on the first frame of a new exposure. A history read where the
/// pixel was, rather than where its surface was, holds the colour the pixel
/// had before the edge reached it, and an unscaled one holds the light of
/// the exposure before.
const HOLD: f32 = 0.1;
/// The most a pixel far from the edge strays from the colour the view
/// draws there without a resolve.
const FAR: f32 = 0.01;

/// Where the right edge of the green depth-tested immediate quad falls, in
/// pixels from the game view's left: on the line between two columns, so
/// unjittered it covers each pixel of the row whole or not at all, at one
/// sample per pixel and at four.
const IMMEDIATE_EDGE: f32 = 30.0;
/// The last column the immediate quad covers.
const IMMEDIATE_COLUMN: u32 = 29;
/// Where the immediate overlay band starts and ends: its left edge a fifth
/// of a pixel left of the centre of the column it starts in, so a jitter
/// would move that column in and out of it.
const OVERLAY_LEFT: f32 = 50.3;
const OVERLAY_RIGHT: f32 = 54.0;
/// The first column the overlay band covers.
const OVERLAY_COLUMN: u32 = 50;
const GREEN: [f32; 4] = [0.0, 1.0, 0.0, 1.0];
const WHITE: [f32; 4] = [1.0; 4];

/// The checked row of a frame, in linear display colour.
type Row = Vec<[f32; 3]>;

/// The mixed app's Camera3D looking orthographically at quads, one world
/// unit to a pixel, with the filters that blur edges off.
struct TemporalView {
    app: App,
    target: FrameTarget,
    camera3d: Entity,
    /// The phases the jitter goes through, which the settled checks span.
    phases: usize,
    config: String,
}

impl TemporalView {
    fn new(gpu: &GpuDevice, samples: u32, scale: f32) -> Self {
        let (mut app, target, camera3d) = composed_mixed_app(gpu, false, &[], true, samples);
        app.world.resource_mut::<RenderTargetSettings>().render_scale = scale;
        look_orthographically(&mut app, camera3d);
        {
            // Filters that blend a pixel with its neighbours would blur the
            // edge the checks read.
            let mut pipeline = app.world.resource_mut::<AcaciaRenderer>();
            pipeline.set_feature_enabled("acacia::anti_aliasing", false);
            pipeline.set_feature_enabled("acacia::bloom", false);
        }
        app.world.register_component::<MeshFilter>("MeshFilter");
        app.world.register_component::<MeshRenderer>("MeshRenderer");
        let render_size = (SIZE as f32 * scale).round() as u32;
        let phases = jitter_phase_count((render_size, render_size), (SIZE, SIZE));
        Self {
            app,
            target,
            camera3d,
            phases: phases as usize,
            config: format!("{samples}x at render scale {scale}"),
        }
    }

    fn resolve_temporally(&mut self) {
        self.app
            .world
            .resource_mut::<AcaciaRenderer>()
            .add_feature(Box::new(AcaciaTemporalAntiAliasingFeature::new()));
    }

    /// Render a frame and read its checked row back.
    fn frame(&mut self, gpu: &GpuDevice) -> Row {
        let pixels = render(&mut self.app, &self.target, gpu);
        (0..SIZE)
            .map(|column| {
                let start = ((ROW * SIZE + column) * 4) as usize;
                std::array::from_fn(|channel| srgb_to_linear(pixels[start + channel]))
            })
            .collect()
    }

    fn frames(&mut self, gpu: &GpuDevice, count: usize) -> Vec<Row> {
        (0..count).map(|_| self.frame(gpu)).collect()
    }

    /// Render a frame with a green depth-tested immediate quad covering the
    /// view left of `edge` and a white immediate overlay band, and read its
    /// checked row back. The queue empties after each frame.
    fn immediate_frame(&mut self, gpu: &GpuDevice, edge: f32) -> Row {
        {
            let mut gizmos = self.app.world.resource_mut::<Gizmos3D>();
            let [a, b, c, d] = pixel_rect(-(SIZE as f32), edge).map(Vec3::from_array);
            let green = Color::new(GREEN[0], GREEN[1], GREEN[2], GREEN[3]);
            let white = Color::new(WHITE[0], WHITE[1], WHITE[2], WHITE[3]);
            {
                let mut depth = gizmos.with_depth_mode(GizmoDepthMode::DepthTested);
                depth.triangle(a.to_script(), b.to_script(), c.to_script(), green);
                depth.triangle(a.to_script(), c.to_script(), d.to_script(), green);
            }
            let [a, b, c, d] = pixel_rect(OVERLAY_LEFT, OVERLAY_RIGHT).map(Vec3::from_array);
            let mut overlay = gizmos.with_depth_mode(GizmoDepthMode::Overlay);
            overlay.triangle(a.to_script(), b.to_script(), c.to_script(), white);
            overlay.triangle(a.to_script(), c.to_script(), d.to_script(), white);
        }
        self.frame(gpu)
    }

    fn immediate_frames(&mut self, gpu: &GpuDevice, edge: f32, count: usize) -> Vec<Row> {
        (0..count).map(|_| self.immediate_frame(gpu, edge)).collect()
    }

    /// Spawn a quad in `material` at depth `z` whose left edge falls `left`
    /// pixels from the view's, and which covers the view right of it.
    fn spawn_quad(&mut self, material: impl Material, left: f32, z: f32) -> Entity {
        let id = MaterialId(AssetId::new());
        self.app.world.resource_mut::<MaterialStore>().insert(id, material);
        let quad = self.app.world.spawn();
        self.app.world.add_component(
            quad,
            acacia_render3d::engine::mesh_filter_from_handle(loaded(cube_mesh())),
        );
        self.app
            .world
            .add_component(quad, MeshRenderer::default().with_material(id.into()));
        self.app.world.add_component(quad, covering(left, z));
        quad
    }

    fn move_quad(&mut self, quad: Entity, left: f32, z: f32) {
        *self.app.world.get_component_mut::<WorldTransform3D>(quad).unwrap() = covering(left, z);
    }

    /// Move the camera so the image moves `pixels` right.
    fn pan(&mut self, pixels: f32) {
        let mut wt = self
            .app
            .world
            .get_component_mut::<WorldTransform3D>(self.camera3d)
            .unwrap();
        *wt = acacia_ecs::engine::world_transform_3d(
            wt.position().to_glam() - Vec3::X * pixels,
            wt.rotation().to_glam(),
            wt.scale().to_glam(),
        );
    }

    fn camera(&mut self) -> MutRef<'_, Camera3D> {
        self.app.world.get_component_mut::<Camera3D>(self.camera3d).unwrap()
    }
}

#[test]
fn a_still_edge_settles_on_the_share_of_each_pixel_it_covers() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for (samples, scale) in CONFIGS {
        let mut view = TemporalView::new(&gpu, samples, scale);
        let config = view.config.clone();
        view.spawn_quad(unlit_blue(), EDGE, 10.0);
        // Without a resolve, the view is neither jittered nor blended.
        let unresolved = view.frame(&gpu);
        let red = unresolved[RED_COLUMN as usize];
        let blue = unresolved[BLUE_COLUMN as usize];

        view.resolve_temporally();
        view.frames(&gpu, SETTLE);
        let settled = view.frames(&gpu, view.phases);
        for (index, frame) in settled.iter().enumerate() {
            let far = (
                distance(frame[RED_COLUMN as usize], red),
                distance(frame[BLUE_COLUMN as usize], blue),
            );
            assert!(
                far.0 <= FAR && far.1 <= FAR,
                "at {config}, settled frame {index} strays from the unresolved red and blue \
                 far from the edge by {far:?}, want at most {FAR}"
            );
        }
        for (index, pair) in settled.windows(2).enumerate() {
            let (column, change) = (0..SIZE as usize)
                .map(|column| (column, distance(pair[0][column], pair[1][column])))
                .max_by(|a, b| a.1.total_cmp(&b.1))
                .unwrap();
            assert!(
                change <= STEADY,
                "at {config}, column {column} changes by {change} from settled frame {index} to \
                 the next, want at most {STEADY}"
            );
        }
        // Over the phases, the edge's pixel shows both the quad and the
        // clear: where it is drawn without a resolve, the quad covers its
        // centre, and the pixel is all blue at one sample per pixel.
        let edge = mean(&settled, EDGE_COLUMN);
        let shares = (edge[0] / red[0], edge[2] / blue[2]);
        assert!(
            shares.0 >= 0.1 && shares.1 >= 0.1,
            "at {config}, the edge's pixel settles on {edge:?}, a share {shares:?} of the red \
             and the blue, want at least 0.1 of each"
        );
    }
}

#[test]
fn the_history_follows_the_image_as_an_object_or_the_camera_moves() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for (samples, scale) in CONFIGS {
        let mut view = TemporalView::new(&gpu, samples, scale);
        let config = view.config.clone();
        let quad = view.spawn_quad(unlit_blue(), EDGE, 10.0);
        view.resolve_temporally();
        view.frames(&gpu, SETTLE);
        let settled = view.frames(&gpu, view.phases);
        let still = mean(&settled, EDGE_COLUMN);
        let red = settled[0][RED_COLUMN as usize];

        // The quad moves right and writes its motion: the edge's pixel
        // follows it with its history, and the pixels it leaves are the
        // clear's red again.
        for step in 1..=MOVES {
            view.move_quad(quad, EDGE + (STEP * step) as f32, 10.0);
            let frame = view.frame(&gpu);
            let column = EDGE_COLUMN + STEP * step;
            let strays = distance(frame[column as usize], still);
            assert!(
                strays <= HOLD,
                "at {config}, the moving quad's edge in column {column} shows {:?}, {strays} \
                 from the settled {still:?}, want at most {HOLD}",
                frame[column as usize]
            );
            for left in EDGE_COLUMN..=column - TRAIL {
                let trail = distance(frame[left as usize], red);
                assert!(
                    trail <= FAR,
                    "at {config}, column {left}, which the quad left, shows {:?} with its edge \
                     in column {column}, {trail} from the clear's red, want at most {FAR}",
                    frame[left as usize]
                );
            }
        }

        // Settled again, the camera moves the image right: the history
        // follows the camera's own motion.
        view.frames(&gpu, SETTLE);
        let start = EDGE_COLUMN + STEP * MOVES;
        for step in 1..=MOVES {
            view.pan(STEP as f32);
            let frame = view.frame(&gpu);
            let column = start + STEP * step;
            let strays = distance(frame[column as usize], still);
            assert!(
                strays <= HOLD,
                "at {config}, the panned edge in column {column} shows {:?}, {strays} from the \
                 settled {still:?}, want at most {HOLD}",
                frame[column as usize]
            );
        }
    }
}

#[test]
fn a_change_of_exposure_rescales_the_history() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for (samples, scale) in CONFIGS {
        let mut view = TemporalView::new(&gpu, samples, scale);
        let config = view.config.clone();
        let exposure = {
            let mut camera = view.camera();
            let mut exposure = camera.exposure();
            exposure.mode = Some(ExposureMode::Fixed);
            camera.set_exposure(exposure).unwrap();
            exposure
        };
        // Both quads glow in the scene's light, which exposure scales,
        // at half of white at the first exposure: a red one behind the whole
        // view and a blue one in front, right of the edge.
        let strength = 0.5 / exposure.exposure_multiplier_at(exposure.ev100);
        view.spawn_quad(glowing([1.0, 0.0, 0.0], strength), -2.0 * SIZE as f32, 0.0);
        view.spawn_quad(glowing([0.0, 0.0, 1.0], strength), EDGE, 10.0);
        view.resolve_temporally();
        let before = view.frames(&gpu, SETTLE).pop().unwrap();

        // Two stops brighter: the scene comes out four times as bright, and
        // so does the history, from the first frame.
        let mut camera = view.camera();
        let mut exposure = camera.exposure();
        exposure.ev100 -= 2.0;
        camera.set_exposure(exposure).unwrap();
        let first = view.frame(&gpu);
        let brighter = (before[RED_COLUMN as usize][0], first[RED_COLUMN as usize][0]);
        assert!(
            brighter.1 > brighter.0 * 1.2,
            "at {config}, the red far from the edge goes from {} to {} with two stops more \
             exposure, want it brighter",
            brighter.0,
            brighter.1
        );
        view.frames(&gpu, SETTLE);
        let settled = mean(&view.frames(&gpu, view.phases), EDGE_COLUMN);
        let edge = first[EDGE_COLUMN as usize];
        let strays = distance(edge, settled);
        assert!(
            strays <= HOLD,
            "at {config}, the edge's pixel shows {edge:?} on the first frame of the new \
             exposure, {strays} from the {settled:?} it settles on, want at most {HOLD}"
        );
    }
}

#[test]
fn immediate_primitives_hold_still_and_resolve_from_the_current_frame() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    // At a lower render scale, the upscale to the output filters the
    // immediate quad's edge into its neighbours.
    for samples in [1, 4] {
        let mut view = TemporalView::new(&gpu, samples, 1.0);
        let config = format!("{samples}x");
        view.spawn_quad(unlit_blue(), BLUE_COLUMN as f32, 10.0);
        // Without a resolve, the view is neither jittered nor blended.
        let unresolved = view.immediate_frame(&gpu, IMMEDIATE_EDGE);
        let green = unresolved[IMMEDIATE_COLUMN as usize];
        let red = unresolved[IMMEDIATE_COLUMN as usize + 1];

        // Settled, the pixels either side of the quad's edge and of the
        // overlay's show what the unresolved view does, in every phase:
        // the primitives hold still, the pixels they cover are this
        // frame's, and they stay out of their neighbours' resolve.
        view.resolve_temporally();
        view.immediate_frames(&gpu, IMMEDIATE_EDGE, SETTLE);
        let settled = view.immediate_frames(&gpu, IMMEDIATE_EDGE, view.phases);
        let columns = [
            IMMEDIATE_COLUMN,
            IMMEDIATE_COLUMN + 1,
            OVERLAY_COLUMN - 1,
            OVERLAY_COLUMN,
        ];
        for (index, frame) in settled.iter().enumerate() {
            for column in columns.map(|column| column as usize) {
                let strays = distance(frame[column], unresolved[column]);
                assert!(
                    strays <= FAR,
                    "at {config}, settled frame {index} shows {:?} in column {column}, {strays} \
                     from the unresolved {:?}, want at most {FAR}",
                    frame[column],
                    unresolved[column]
                );
            }
        }

        // The quad grows right without writing motion: the pixels it
        // newly covers show it from the first frame, and the pixels it
        // gives back as it shrinks show the clear's red again.
        let mut check = |edge: f32, covered: bool, columns: std::ops::RangeInclusive<u32>| {
            let frame = view.immediate_frame(&gpu, edge);
            let want = if covered { green } else { red };
            for column in columns {
                let strays = distance(frame[column as usize], want);
                assert!(
                    strays <= FAR,
                    "at {config}, with the quad's edge at {edge}, column {column} shows {:?}, \
                     {strays} from the {want:?} it shows {}, want at most {FAR}",
                    frame[column as usize],
                    if covered { "covered" } else { "uncovered" }
                );
            }
        };
        for step in 1..=MOVES {
            let last = IMMEDIATE_COLUMN + STEP * step;
            check((last + 1) as f32, true, last + 1 - STEP..=last);
        }
        for step in 1..=MOVES {
            let last = IMMEDIATE_COLUMN + STEP * (MOVES - step);
            check((last + 1) as f32, false, last + 1..=last + STEP);
        }
    }
}

/// The corners of a rectangle at depth 20, in front of the quads, from
/// `left` to `right` pixels from the view's left and over every row, in
/// the world `look_orthographically` sees.
fn pixel_rect(left: f32, right: f32) -> [[f32; 3]; 4] {
    let half = SIZE as f32 / 2.0;
    let (top, bottom) = (2.0 * SIZE as f32, -2.0 * SIZE as f32);
    [
        [left - half, bottom, 20.0],
        [right - half, bottom, 20.0],
        [right - half, top, 20.0],
        [left - half, top, 20.0],
    ]
}

/// Where a quad at depth `z` lies in the world `look_orthographically`
/// sees, its left edge `left` pixels from the view's and four views wide
/// and tall, so it covers the view right of its edge wherever that is:
/// world x is pixel x - 32 and world y is 32 - pixel y, and the unit cube
/// is centred on its position.
fn covering(left: f32, z: f32) -> WorldTransform3D {
    let half = SIZE as f32 / 2.0;
    let side = 4.0 * SIZE as f32;
    acacia_ecs::engine::world_transform_3d(
        Vec3::new(left + side / 2.0 - half, 0.0, z),
        Quat::IDENTITY,
        Vec3::new(side, side, 1.0),
    )
}

fn unlit_blue() -> UnlitMaterial {
    UnlitMaterial::default().with_base_color(acacia_core::Color::new(0.0, 0.0, 1.0, 1.0))
}

/// A black PBR material glowing `color` at `strength`.
fn glowing(color: [f32; 3], strength: f32) -> PbrMaterial {
    PbrMaterial::default()
        .with_base_color(acacia_core::Color::BLACK)
        .with_emissive_color(color)
        .with_emissive_strength(strength)
}

/// The mean colour of `column` over `frames`.
fn mean(frames: &[Row], column: u32) -> [f32; 3] {
    let count = frames.len().max(1) as f32;
    std::array::from_fn(|channel| frames.iter().map(|frame| frame[column as usize][channel]).sum::<f32>() / count)
}

/// The largest difference between `a` and `b` in any channel.
fn distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    (0..3)
        .map(|channel| (a[channel] - b[channel]).abs())
        .fold(0.0, f32::max)
}

/// The linear value of the sRGB-encoded channel `byte` the game view
/// stores.
fn srgb_to_linear(byte: u8) -> f32 {
    let encoded = f32::from(byte) / 255.0;
    if encoded <= 0.04045 {
        encoded / 12.92
    } else {
        ((encoded + 0.055) / 1.055).powf(2.4)
    }
}

#[test]
fn temporal_aa_keeps_render_resolution_when_the_output_is_larger() {
    use acacia_render::{AcaciaRenderFeature, RenderPassEvent};
    use std::sync::{Arc, Mutex};
    /// Reads the size of the temporal resolve, just after it draws.
    struct ResolveSize(Arc<Mutex<Vec<(u32, u32)>>>);
    impl AcaciaRenderFeature for ResolveSize {
        fn id(&self) -> &'static str {
            "test::temporal_resolve_size"
        }
        fn event(&self) -> Option<RenderPassEvent> {
            Some(RenderPassEvent::PostProcessing)
        }
        fn order(&self) -> i32 {
            50
        }
        fn name(&self) -> &str {
            "Temporal resolve size"
        }
        fn add_passes(&self, graph: &mut acacia_render::RenderGraph, ctx: &acacia_render::RenderGraphContext<'_>) {
            let _ = acacia_render::engine::with_rhi_and_world(graph, ctx, |graph, _world| {
                let sizes = Arc::clone(&self.0);
                graph.add_compute_pass("temporal_size_probe", |builder| {
                    let id = builder.read(acacia_post::temporal_aa::TEMPORAL_HDR);
                    builder.keep();
                    builder.set_compute_execute(move |_, resources| {
                        let handle = resources.allocations.texture_handle(id).unwrap();
                        let texture = resources.textures.texture(handle).unwrap();
                        sizes.lock().unwrap().push((texture.width(), texture.height()));
                    });
                });
            });
        }
    }

    impl acacia_render::engine::NativeRenderFeature for ResolveSize {}
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    for (samples, scale) in CONFIGS {
        let mut view = TemporalView::new(&gpu, samples, scale);
        view.resolve_temporally();
        let sizes = Arc::new(Mutex::new(Vec::new()));
        {
            let mut pipeline = view.app.world.resource_mut::<AcaciaRenderer>();
            pipeline.add_feature(Box::new(ResolveSize(Arc::clone(&sizes))));
        }
        for _ in 0..3 {
            assert_eq!(view.frame(&gpu).len(), SIZE as usize, "the final output stays native");
        }
        let render_size = (SIZE as f32 * scale).round() as u32;
        assert_eq!(
            *sizes.lock().unwrap(),
            vec![(render_size, render_size); 3],
            "TAA resolves at the render extent, including continued history: {}",
            view.config
        );
    }
}
