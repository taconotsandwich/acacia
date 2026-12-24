//! A ring that keeps its frames on the GPU: the play child copies each frame
//! it draws into the texture of a slot the editor shared, and the editor reads
//! there the frame the built player renders, byte for byte. A new ring holds
//! the redrawn frame once the session answers, as a ring in memory does. A
//! ring whose textures never arrived is refused as not shared, and the
//! backend presents into a ring in memory next, as the editor falls back to.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use acacia_editor_play::frame_handles::FRAME_SLOT_USAGE;
use acacia_editor_play::frame_ring::{FRAME_RING_SLOTS, FrameRing, FrameStorage};
use acacia_editor_play::{
    FrameDescriptor, PlayError, PlayModeBackend, PlaySessionStart, PresentTarget, SharedFrameSlots,
};
use acacia_editor_runtime::RuntimePlayBackend;
use acacia_gpu::api::Texture;
use acacia_gpu::{GpuDevice, read_texture_rgba8};
use acacia_gpu_test_support::gpu_or_skip;
use acacia_paths::AcaciaPaths;
use acacia_rhi::TextureDescriptor;
use acacia_rhi::{Extent3d, TextureDimension, TextureFormat};

use super::one_render_at_a_time;
use super::player_parity::{
    HEIGHT, WIDTH, assert_same_frame, parity_world, render_in_built_player, settle, shows_the_fixture, stage_project,
};

/// How long the child's GPU may take to finish copying a frame into a slot.
const PUBLISH_TIMEOUT: Duration = Duration::from_secs(10);

#[test]
fn a_ring_on_the_gpu_holds_the_frame_the_built_player_renders() {
    let _guard = one_render_at_a_time();
    let world = parity_world();
    let temp = tempfile::tempdir().expect("tempdir");
    let (project, assets) = stage_project(temp.path());
    let Some(rendered) = render_in_built_player(
        &world,
        &project,
        &assets,
        &temp.path().join("data"),
        (WIDTH, HEIGHT),
        shows_the_fixture,
    ) else {
        return;
    };
    let config = super::graphics_config();
    let Some(editor) = gpu_or_skip(GpuDevice::new_with_config(&config)) else {
        return;
    };
    if !super::shares_textures(&editor) {
        eprintln!("skip: the selected backend does not share textures");
        return;
    }
    let (ring, present) = new_ring(temp.path(), 1, FrameStorage::Gpu);
    let mut backend = backend(temp.path());
    let textures = share_slots(&mut backend, &editor, 1);
    backend.set_present(present).expect("set present");
    backend
        .enter(PlaySessionStart::new(&world, &project))
        .unwrap_or_else(|error| panic!("enter play: {error}"));

    let mut shown = 0;
    let presented = settle("the shared slots", shows_the_fixture, |_| {
        backend.step(1).expect("step");
        let (slot, sequence) = next_frame(&ring, shown);
        shown = sequence;
        let pixels = pollster::block_on(read_texture_rgba8(&editor, &textures[slot], WIDTH, HEIGHT));
        ring.release_slot(slot);
        pixels
    });
    backend.exit().expect("exit play");

    assert_same_frame("the frame in the shared slot", &presented, &rendered);
}

#[test]
fn a_session_redraws_into_a_new_ring_on_the_gpu_before_it_answers() {
    let _guard = one_render_at_a_time();
    let world = parity_world();
    let temp = tempfile::tempdir().expect("tempdir");
    let (project, assets) = stage_project(temp.path());
    let Some(rendered) = render_in_built_player(
        &world,
        &project,
        &assets,
        &temp.path().join("data"),
        (WIDTH, HEIGHT),
        shows_the_fixture,
    ) else {
        return;
    };
    let config = super::graphics_config();
    let Some(editor) = gpu_or_skip(GpuDevice::new_with_config(&config)) else {
        return;
    };
    if !super::shares_textures(&editor) {
        eprintln!("skip: the selected backend does not share textures");
        return;
    }
    let (first, present) = new_ring(temp.path(), 1, FrameStorage::Gpu);
    let mut backend = backend(temp.path());
    let first_textures = share_slots(&mut backend, &editor, 1);
    backend.set_present(present).expect("set present");
    backend
        .enter(PlaySessionStart::new(&world, &project))
        .unwrap_or_else(|error| panic!("enter play: {error}"));
    let mut shown = 0;
    settle("the first ring", shows_the_fixture, |_| {
        backend.step(1).expect("step");
        let (slot, sequence) = next_frame(&first, shown);
        shown = sequence;
        let pixels = pollster::block_on(read_texture_rgba8(&editor, &first_textures[slot], WIDTH, HEIGHT));
        first.release_slot(slot);
        pixels
    });
    let frame = backend.step(0).expect("ask for the frame").frame;

    // A paused Game View that resizes shows the new ring as soon as the
    // session answers, as a ring in memory does.
    let (second, present) = new_ring(temp.path(), 2, FrameStorage::Gpu);
    let second_textures = share_slots(&mut backend, &editor, 2);
    backend.set_present(present).expect("present into the new ring");
    let (slot, _) = second
        .claim_read(0)
        .expect("the session answered before its redrawn frame was in the new ring");
    let redrawn = pollster::block_on(read_texture_rgba8(&editor, &second_textures[slot], WIDTH, HEIGHT));
    second.release_slot(slot);
    let after = backend.step(0).expect("ask for the frame").frame;
    backend.exit().expect("exit play");

    assert_eq!(after, frame, "a redraw advanced the game");
    assert_same_frame("the frame redrawn into the new ring", &redrawn, &rendered);
}

#[test]
fn a_ring_on_the_gpu_without_its_textures_is_refused_and_a_ring_in_memory_presents_next() {
    let _guard = one_render_at_a_time();
    let world = parity_world();
    let temp = tempfile::tempdir().expect("tempdir");
    let (project, assets) = stage_project(temp.path());
    let Some(rendered) = render_in_built_player(
        &world,
        &project,
        &assets,
        &temp.path().join("data"),
        (WIDTH, HEIGHT),
        shows_the_fixture,
    ) else {
        return;
    };
    let (_gpu_ring, unshared) = new_ring(temp.path(), 1, FrameStorage::Gpu);
    let mut backend = backend(temp.path());
    backend.set_present(unshared).expect("set present");

    match backend.enter(PlaySessionStart::new(&world, &project)) {
        Err(PlayError::FramesNotShared(message)) => assert!(
            message.contains("generation 1"),
            "the refusal names the ring it has no textures for: {message}"
        ),
        other => panic!("expected a ring without textures to be refused, got {other:?}"),
    }
    assert!(!backend.is_active(), "a refused enter left a session behind");

    let (ring, present) = new_ring(temp.path(), 2, FrameStorage::Memory);
    backend.set_present(present).expect("set present");
    backend
        .enter(PlaySessionStart::new(&world, &project))
        .unwrap_or_else(|error| panic!("enter play: {error}"));
    let mut shown = 0;
    let presented = settle("the ring in memory", shows_the_fixture, |deadline| {
        backend.step(1).expect("step");
        let frame = loop {
            if let Some(frame) = ring.begin_read(shown) {
                break frame;
            }
            assert!(
                Instant::now() < deadline,
                "the session published no frame after sequence {shown}"
            );
            std::thread::sleep(Duration::from_millis(1));
        };
        shown = frame.sequence();
        let row = (WIDTH * 4) as usize;
        frame
            .bytes()
            .chunks(ring.row_stride() as usize)
            .take(HEIGHT as usize)
            .flat_map(|stride| &stride[..row])
            .copied()
            .collect()
    });
    backend.exit().expect("exit play");

    assert_same_frame("the frame in memory", &presented, &rendered);
}

fn backend(temp: &Path) -> RuntimePlayBackend {
    crate::initialize_editor_registry();
    RuntimePlayBackend::new(&["acacia-rendering2d"]).with_user_paths(AcaciaPaths::from_root(temp.join("user")))
}

/// Make the slot textures of the ring of `generation` on `editor`, as the
/// editor does, and share them with `backend`.
fn share_slots(backend: &mut RuntimePlayBackend, editor: &GpuDevice, generation: u64) -> Vec<Texture> {
    let (textures, memories): (Vec<Texture>, Vec<_>) = (0..FRAME_RING_SLOTS)
        .map(|_| {
            editor
                .create_shared_texture(&slot_descriptor())
                .expect("the native backends share textures")
        })
        .unzip();
    backend
        .share_frame_slots(SharedFrameSlots {
            descriptor: FrameDescriptor::new(generation, WIDTH, HEIGHT).unwrap(),
            memories,
        })
        .expect("share the slots");
    textures
}

/// A ring the editor would show, keeping its frames in `storage`, and the
/// target that names it.
fn new_ring(temp: &Path, generation: u64, storage: FrameStorage) -> (FrameRing, PresentTarget) {
    let ring_path: PathBuf = temp.join(format!("game-{generation}.ring"));
    let ring = FrameRing::create(
        &ring_path,
        FrameDescriptor::new(generation, WIDTH, HEIGHT).unwrap(),
        storage,
    )
    .expect("create ring");
    let present = PresentTarget {
        ring_path,
        descriptor: ring.descriptor(),
        scale: 1.0,
    };
    (ring, present)
}

/// The texture behind each slot, as the editor makes it.
fn slot_descriptor() -> TextureDescriptor {
    TextureDescriptor::new(
        Extent3d {
            width: WIDTH,
            height: HEIGHT,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        TextureFormat::Rgba8UnormSrgb,
        FRAME_SLOT_USAGE,
    )
    .with_label("shared play frame slot")
}

/// Wait for the child to publish a frame newer than `shown` and claim it.
/// The child marks a slot Ready only once its GPU has copied the frame in,
/// which may be after the step that drew it has answered.
fn next_frame(ring: &FrameRing, shown: u64) -> (usize, u64) {
    let deadline = Instant::now() + PUBLISH_TIMEOUT;
    loop {
        if let Some(claimed) = ring.claim_read(shown) {
            return claimed;
        }
        assert!(
            Instant::now() < deadline,
            "the child published no frame after sequence {shown}"
        );
        std::thread::sleep(Duration::from_millis(1));
    }
}
