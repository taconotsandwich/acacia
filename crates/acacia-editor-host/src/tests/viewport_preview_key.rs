use super::ViewportPreviewKey;

fn package(world: &'static str, subject: &str, content: &str) -> ViewportPreviewKey {
    ViewportPreviewKey::Package {
        world,
        subject: subject.into(),
        content: content.into(),
    }
}

#[test]
fn a_package_preview_frames_when_it_opens() {
    let opened = package("clip", "clip:a", "1");
    assert!(!opened.preserves_framing(None));
    assert!(!opened.preserves_framing(Some(&ViewportPreviewKey::World)));
    assert!(!opened.preserves_framing(Some(&ViewportPreviewKey::Empty { context: "clip" })));
}

#[test]
fn a_package_preview_keeps_the_orbit_while_its_subject_stays() {
    let opened = package("pose-mask", "pose:a", "1");
    let redrawn = package("pose-graph", "pose:a", "2");
    assert_ne!(redrawn, opened);
    assert!(redrawn.preserves_framing(Some(&opened)));
    assert!(!package("pose-graph", "pose:b", "1").preserves_framing(Some(&opened)));
}

#[test]
fn only_a_package_preview_keeps_the_orbit() {
    let opened = package("clip", "clip:a", "1");
    assert!(!ViewportPreviewKey::World.preserves_framing(Some(&opened)));
}
