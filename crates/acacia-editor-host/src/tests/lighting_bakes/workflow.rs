use super::*;
use crate::render_coordinator::VisibleRenderers;
use crate::viewport::ViewportRenderer;
use acacia_editor::session::{EditorJobSnapshot, EditorJobStatus};
use std::time::{Duration, Instant};

fn renderer() -> RenderCoordinator {
    RenderCoordinator::new(
        Some(VisibleRenderers {
            viewport: Box::new(ViewportRenderer::new_without_gpu(1, 1)),
            asset_preview: Box::new(ViewportRenderer::new_without_gpu(1, 1)),
            game_view: Box::new(ViewportRenderer::new_without_gpu(1, 1)),
        }),
        0,
    )
}

fn start(
    work: &mut LightingBakes,
    session: &mut EditorSession,
    render: &RenderCoordinator,
    project: &std::path::Path,
) -> EditorJobId {
    std::fs::write(
        project.join("assets/fast.acaciadata"),
        "type = \"LightingBakeProfile\"\nsamples = 8\nbounces = 1\n",
    )
    .unwrap();
    work.start(
        session,
        render,
        LightingBakeAction::Scene {
            profile: Some("assets/fast.acaciadata".into()),
        },
    )
    .unwrap()
}

fn job(session: &EditorSession, id: EditorJobId) -> EditorJobSnapshot {
    session.jobs().into_iter().find(|job| job.id == id).unwrap()
}

fn settle(
    work: &mut LightingBakes,
    session: &mut EditorSession,
    render: &RenderCoordinator,
    id: EditorJobId,
) -> (EditorJobSnapshot, bool) {
    let deadline = Instant::now() + Duration::from_secs(20);
    let mut progress = false;
    loop {
        work.tick(session, render);
        let current = job(session, id);
        progress |= current.progress_percent > 0 && current.progress_percent < 100;
        if work.active.is_none() {
            work.shutdown();
            return (current, progress);
        }
        if Instant::now() >= deadline {
            work.shutdown();
            panic!("lighting worker did not reach a terminal result: {current:?}");
        }
        std::thread::yield_now();
    }
}

fn output(project: &std::path::Path) -> std::path::PathBuf {
    ProbeVolumeData::baked_path(
        &project.join("assets/scene.acacia"),
        Uuid::parse_str("00000000-0000-0000-0000-000000000072").unwrap(),
    )
}

#[test]
fn saved_scene_worker_reports_progress_and_publishes_canonical_source_without_world_edits() {
    let (project, mut session) = saved();
    let source = std::fs::read(project.path().join("assets/scene.acacia")).unwrap();
    let render = renderer();
    let mut work = LightingBakes::default();
    let id = start(&mut work, &mut session, &render, project.path());
    assert_eq!(job(&session, id).status, EditorJobStatus::Running);
    assert!(
        !output(project.path()).exists(),
        "start does no synchronous publication"
    );
    let (job, progress) = settle(&mut work, &mut session, &render, id);
    assert_eq!(job.status, EditorJobStatus::Succeeded, "{job:?}");
    assert_eq!(job.progress_percent, 100);
    assert!(
        progress,
        "the real worker reaches the publishing progress boundary"
    );
    assert!(job.message.contains("1 baked lighting"), "{job:?}");
    let path = output(project.path());
    assert_eq!(path.extension().unwrap(), "acaciadata");
    assert!(path.is_file());
    let data = ProbeVolumeData::from_source(&std::fs::read_to_string(path).unwrap()).unwrap();
    assert_eq!(data.counts(), [2, 2, 2]);
    for index in 0..data.probe_count() {
        let sample = data.sample(index).unwrap();
        assert!(sample.validity > 0.0);
        assert_eq!(
            sample.l0,
            glam::Vec3::ZERO,
            "no surface emits static radiance"
        );
        assert_eq!(sample.l1, [glam::Vec3::ZERO; 3]);
        assert_eq!(
            sample.sky_visibility,
            [1.0, 0.0, 0.0, 0.0],
            "open sky stays a separate positive source term"
        );
    }
    assert_eq!(
        std::fs::read(project.path().join("assets/scene.acacia")).unwrap(),
        source
    );
    assert!(!session.has_unsaved_world_changes());
    render.shutdown();
}

#[test]
fn cancellation_and_changed_saved_source_discard_real_worker_results_before_publication() {
    for changed_source in [false, true] {
        let (project, mut session) = saved();
        let render = renderer();
        let mut work = LightingBakes::default();
        let id = start(&mut work, &mut session, &render, project.path());
        if changed_source {
            let path = project.path().join("assets/scene.acacia");
            let mut source = std::fs::read(&path).unwrap();
            source.extend_from_slice(b"\n# Saved source changed externally.\n");
            std::fs::write(path, source).unwrap();
        } else {
            assert!(work.cancel(&mut session, id, Some(&render)));
        }
        let (job, _) = settle(&mut work, &mut session, &render, id);
        assert_eq!(
            job.status,
            EditorJobStatus::Cancelled,
            "changed={changed_source}: {job:?}"
        );
        assert!(!output(project.path()).exists());
        assert!(!session.has_unsaved_world_changes());
        render.shutdown();
    }
}

#[test]
fn occupied_destination_reports_real_publication_failure_and_preserves_saved_world() {
    let (project, mut session) = saved();
    let path = output(project.path());
    std::fs::create_dir_all(&path).unwrap();
    let sentinel = path.join("unrelated");
    std::fs::write(&sentinel, b"preserve unrelated bytes").unwrap();
    let source = std::fs::read(project.path().join("assets/scene.acacia")).unwrap();
    let render = renderer();
    let mut work = LightingBakes::default();
    let id = start(&mut work, &mut session, &render, project.path());
    let (job, _) = settle(&mut work, &mut session, &render, id);
    assert_eq!(job.status, EditorJobStatus::Failed, "{job:?}");
    assert!(job.message.contains("publication failed"), "{job:?}");
    assert_eq!(
        std::fs::read(sentinel).unwrap(),
        b"preserve unrelated bytes"
    );
    assert!(path.is_dir());
    assert_eq!(
        std::fs::read(project.path().join("assets/scene.acacia")).unwrap(),
        source
    );
    assert!(!session.has_unsaved_world_changes());
    render.shutdown();
}
