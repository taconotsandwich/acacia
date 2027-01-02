//! The instance table every 3D draw reads its transforms from: what the GPU
//! holds for each drawn cube against the world's transforms, and the motion
//! of cubes that stop and cubes that teleport.

use super::*;
use acacia_core::engine::EntityBits;
use acacia_core::engine::{ToGlam, ToScript};
use acacia_ecs::{Children, Parent, Transform3D};
use acacia_material::DrawCommand;
use acacia_render3d::{InstanceData, InstanceTable};
use glam::Mat4;

/// Largest difference, relative to the element's magnitude past 1, between a
/// matrix element the GPU holds and the CPU reference, which composes the
/// transform's factors with rounding of its own.
const TOLERANCE: f32 = 1e-5;

/// Where the moving cubes end up, in pixels: unlit, then PBR.
const MOVED: [Vec2; 2] = [Vec2::new(8.75, 8.25), Vec2::new(8.75, 40.25)];

/// The CPU reference for the model matrix of `pose`.
fn reference(pose: &WorldTransform3D) -> Mat4 {
    Mat4::from_translation(pose.position().to_glam())
        * Mat4::from_quat(pose.rotation().to_glam())
        * Mat4::from_scale(pose.scale().to_glam())
}

fn assert_close(got: [[f32; 4]; 4], want: Mat4, case: &str) {
    for (column, (got, want)) in got.iter().zip(want.to_cols_array_2d()).enumerate() {
        for (row, (got, want)) in got.iter().zip(want).enumerate() {
            assert!(
                (got - want).abs() <= TOLERANCE * want.abs().max(1.0),
                "{case} [{column}][{row}]: got {got}, want {want}"
            );
        }
    }
}

/// Check the GPU's copy of each cube's record: its model matrix against the
/// cube's transform now, and its previous one against `previous`.
fn check_records(app: &App, gpu: &GpuDevice, cubes: &[(Entity, WorldTransform3D)], case: &str) {
    let table = app.world.resource::<InstanceTable>();
    let buffers = app.world.resource::<acacia_gpu::BufferStore>();
    let buffer = buffers
        .get(table.buffer().expect("the table has a GPU buffer"))
        .unwrap();
    let size = size_of::<InstanceData>() as u64;
    for &(cube, previous) in cubes {
        let slot = table.slot_of(cube).expect("each drawn cube holds a slot");
        let start = u64::from(slot) * size;
        let bytes = pollster::block_on(gpu.read_buffer(buffer, start..start + size, None)).unwrap();
        let record: InstanceData = bytemuck::pod_read_unaligned(&bytes);
        let current = *app.world.get_component::<WorldTransform3D>(cube).unwrap();
        assert_eq!(record.entity_index, cube.index(), "{case}: slot {slot}");
        assert_close(
            record.model_matrix,
            reference(&current),
            &format!("{case}: {cube:?} model"),
        );
        assert_close(
            record.previous_model_matrix,
            reference(&previous),
            &format!("{case}: {cube:?} previous model"),
        );
    }
}

/// Check that the frame drew each cube once, through its own table slot: the
/// PBR cubes in the G-buffer pass and the unlit ones in the unlit pass,
/// batched into `OpaqueBatches`.
fn check_draws(app: &App, unlit: &[Entity], pbr: &[Entity]) {
    let table = app.world.resource::<InstanceTable>();
    let lists = app.world.resource::<acacia_material::DrawLists>();
    let batches = app.world.resource::<acacia_material::OpaqueBatches>();
    let drawn = |draws: &[DrawCommand]| {
        let mut drawn: Vec<_> = draws.iter().map(|draw| (draw.entity_index, draw.slot)).collect();
        drawn.sort_unstable();
        drawn
    };
    let expected = |cubes: &[Entity]| {
        let mut expected: Vec<_> = cubes
            .iter()
            .map(|&cube| (cube.index(), table.slot_of(cube).unwrap()))
            .collect();
        expected.sort_unstable();
        expected
    };
    assert_eq!(drawn(&lists.gbuffer), expected(pbr), "G-buffer draws");
    assert_eq!(drawn(&lists.unlit), expected(unlit), "unlit draws");
    assert!(batches.has_bucket(acacia_material::OpaqueBucket::GBuffer));
    assert!(batches.has_bucket(acacia_material::OpaqueBucket::Unlit));
}

#[test]
fn cubes_that_stop_or_teleport_hold_still_after() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let (mut app, target, camera) = composed_mixed_app(&gpu, false, &[("motion-vectors-test", TEST_SHADERS)], true, 1);
    look_orthographically(&mut app, camera);
    install_probe(&mut app, &gpu);
    app.world.register_component::<MeshFilter>("MeshFilter");
    app.world.register_component::<MeshRenderer>("MeshRenderer");
    app.world.register_component::<Transform3D>("Transform3D");
    app.world.register_component::<Parent>("Parent");
    app.world.register_component::<Children>("Children");
    let movers = [
        spawn_cube(&mut app, unlit_blue(), MOVED[0] - MOVE),
        spawn_cube(&mut app, glowing_blue(), MOVED[1] - MOVE),
    ];
    let jumpers = [
        spawn_cube(&mut app, unlit_blue(), Vec2::new(44.0, 8.0)),
        spawn_cube(&mut app, glowing_blue(), Vec2::new(44.0, 40.0)),
    ];
    let cubes = [movers, jumpers].concat();
    // Each cube with its transform now, the previous one of a cube that
    // holds still.
    let still = |app: &App| {
        cubes
            .iter()
            .map(|&cube| {
                let pose = *app.world.get_component::<WorldTransform3D>(cube).unwrap();
                (cube, pose)
            })
            .collect::<Vec<_>>()
    };

    // Drawn for the first time, nothing has moved.
    let (_, motion) = render_probed(&mut app, &target, &gpu);
    check_rows(&motion, |_| None, "the first frame");
    let first = still(&app);
    check_records(&app, &gpu, &first, "the first frame");
    check_draws(&app, &[movers[0], jumpers[0]], &[movers[1], jumpers[1]]);

    // The movers move; the jumpers teleport 4 pixels left, to cover
    // columns 40 to 55.
    for (mover, min) in movers.into_iter().zip(MOVED) {
        *app.world.get_component_mut::<WorldTransform3D>(mover).unwrap() = covering(min);
    }
    for jumper in jumpers {
        let pose = *app.world.get_component::<WorldTransform3D>(jumper).unwrap();
        let destination = Transform3D::identity()
            .with_local_position((pose.position().to_glam() - Vec3::X * 4.0).to_script())
            .with_local_rotation(pose.rotation())
            .with_local_scale(pose.scale());
        app.world.teleport_transform_3d(jumper, destination).unwrap();
    }
    let (_, motion) = render_probed(&mut app, &target, &gpu);
    check_rows(
        &motion,
        |column| (9..=24).contains(&column).then_some(MOVE),
        "the frame the movers moved and the jumpers teleported",
    );
    let mut moved = still(&app);
    for (entry, before) in moved.iter_mut().zip(&first).take(movers.len()) {
        entry.1 = before.1;
    }
    check_records(&app, &gpu, &moved, "the frame of the moves");

    // Nothing moves: the movers' records settle the frame after they stop.
    let (_, motion) = render_probed(&mut app, &target, &gpu);
    check_rows(&motion, |_| None, "the frame after the moves");
    check_records(&app, &gpu, &still(&app), "the frame after the moves");
    check_draws(&app, &[movers[0], jumpers[0]], &[movers[1], jumpers[1]]);

    // A teleport suppresses only its own jump: the next move draws motion.
    for jumper in jumpers {
        let mut wt = app.world.get_component_mut::<WorldTransform3D>(jumper).unwrap();
        *wt = acacia_ecs::engine::world_transform_3d(
            wt.position().to_glam() + Vec3::X,
            wt.rotation().to_glam(),
            wt.scale().to_glam(),
        );
    }
    let (_, motion) = render_probed(&mut app, &target, &gpu);
    check_rows(
        &motion,
        |column| (41..=56).contains(&column).then_some(Vec2::X),
        "the frame the jumpers moved after their teleport",
    );
}
