use super::*;
use acacia_app::FrameWork;
use std::collections::BTreeMap;
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
    mpsc,
};
use std::time::Duration;

struct HeldSecondary {
    work: BTreeMap<AcaciaWindowId, SurfaceWork>,
    held: Option<mpsc::Receiver<()>>,
}

impl FrameSource for HeldSecondary {
    type Frame = AcaciaWindowId;

    fn requested_windows(&self) -> Vec<AcaciaWindowId> {
        requested_windows(self.work.keys().copied(), &self.work)
    }

    fn acquire_one(&mut self, id: AcaciaWindowId) -> Option<AcaciaWindowId> {
        if id != PRIMARY_WINDOW_ID
            && let Some(held) = self.held.take()
        {
            held.recv().unwrap();
        }
        Some(id)
    }
}

#[test]
fn a_new_secondary_waits_for_content_without_holding_main_frames() {
    let secondary = acacia_core::engine::window_id_from_raw(1);
    let (release, held) = mpsc::channel();
    let (done, complete) = mpsc::channel();
    let main_presents = Arc::new(AtomicUsize::new(0));
    let released_after = {
        let main_presents = main_presents.clone();
        std::thread::spawn(move || {
            // Only an escape from the broken acquisition dependency. The
            // verdict is the number of main frames before release.
            let _ = complete.recv_timeout(Duration::from_secs(20));
            let completed = main_presents.load(Ordering::SeqCst);
            release.send(()).unwrap();
            completed
        })
    };
    let mut source = HeldSecondary {
        work: BTreeMap::from([
            (PRIMARY_WINDOW_ID, SurfaceWork::default()),
            (secondary, SurfaceWork::default()),
        ]),
        held: Some(held),
    };
    source.work.get_mut(&PRIMARY_WINDOW_ID).unwrap().presented();
    for _ in 0..3 {
        super::super::surface_work::select_work(
            FrameWork {
                update: false,
                render: true,
                timed: false,
            },
            &mut source.work,
        );
        for id in acquire(&mut source) {
            if id == PRIMARY_WINDOW_ID {
                main_presents.fetch_add(1, Ordering::SeqCst);
            }
            source.work.get_mut(&id).unwrap().presented();
        }
    }
    let _ = done.send(());
    let completed = released_after.join().unwrap();
    assert_eq!(completed, 3, "main frames waited on an unprepared secondary surface");
}

#[test]
fn only_the_primary_surface_widens_to_copy_source_while_a_capture_waits() {
    let presentable = TextureUsages::RENDER_ATTACHMENT;
    let copyable = TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC;
    let primary = PRIMARY_WINDOW_ID;
    let secondary = acacia_core::engine::window_id_from_raw(1);

    assert!(widens_for_capture(primary, true, presentable, copyable));
    assert!(
        !widens_for_capture(secondary, true, presentable, copyable),
        "another window keeps its usage"
    );
    assert!(
        !widens_for_capture(primary, false, presentable, copyable),
        "no capture waits"
    );
    assert!(
        !widens_for_capture(primary, true, copyable, copyable),
        "the surface already carries COPY_SRC"
    );
    assert!(
        !widens_for_capture(primary, true, presentable, presentable),
        "the surface cannot carry COPY_SRC, so the capture fails"
    );
}

#[test]
fn a_primary_frame_copied_after_drawing_waits_for_its_present() {
    assert!(presents_with_submission(PRIMARY_WINDOW_ID, false, false));
    assert!(
        !presents_with_submission(PRIMARY_WINDOW_ID, true, false),
        "a waiting screen capture copies it"
    );
    assert!(
        !presents_with_submission(PRIMARY_WINDOW_ID, false, true),
        "the frame capture reads it back"
    );
    assert!(
        presents_with_submission(acacia_core::engine::window_id_from_raw(1), true, true),
        "no capture copies another window"
    );
}

#[test]
fn only_the_primary_window_target_shows_the_screen() {
    let target = || {
        FrameTarget::imported(
            FrameTargetKind::Swapchain,
            acacia_gpu::GpuTextureId::PLACEHOLDER,
            8,
            8,
            acacia_rhi::TextureFormat::Bgra8UnormSrgb,
        )
    };
    assert!(window_target(PRIMARY_WINDOW_ID, target()).shows_screen());
    assert!(!window_target(acacia_core::engine::window_id_from_raw(1), target()).shows_screen());
}
