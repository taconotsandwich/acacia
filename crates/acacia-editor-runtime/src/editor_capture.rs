//! The World View, drawn offscreen for a project test that drives the Editor
//! authoring session. Each linked package that draws the World View can open
//! one.

use std::{cell::RefCell, rc::Rc};

use acacia_editor::session::EditorSession;
use acacia_engine_packages::ResolvedEnginePackages;
use acacia_test::{FailureKind, TestFailure, TestGpuAdapter};

/// A World View drawing an authoring session's world offscreen.
pub trait EditorCapture {
    /// Draw the session's current world, with its selection, and read the
    /// frame back.
    fn capture(&mut self) -> Result<image::RgbaImage, TestFailure>;
}

/// Open a `width` by `height` World View over an authoring session, on the
/// adapter the test asks for.
pub type OpenEditorCapture = fn(
    Rc<RefCell<EditorSession>>,
    u32,
    u32,
    Option<TestGpuAdapter>,
) -> Result<Box<dyn EditorCapture>, TestFailure>;

/// One package's offscreen World View for Editor project tests.
///
/// The first linked package the project resolves opens the capture, in
/// `order`, lowest first, and by package name where two share a value. A
/// package's value is the position its capture had before it moved out of the
/// runtime, times ten.
pub struct EditorCaptureOpener {
    pub package: &'static str,
    pub order: u16,
    pub open: OpenEditorCapture,
}

#[linkme::distributed_slice]
pub static EDITOR_CAPTURES: [EditorCaptureOpener];

/// How an Editor test opens its offscreen World View in a project that
/// resolves `packages`.
pub(super) fn opener(packages: &ResolvedEnginePackages) -> Result<OpenEditorCapture, TestFailure> {
    EDITOR_CAPTURES
        .iter()
        .filter(|opener| packages.contains(opener.package))
        .min_by_key(|opener| (opener.order, opener.package))
        .map(|opener| opener.open)
        .ok_or_else(|| {
            TestFailure::new(
                FailureKind::Capability,
                "Editor offscreen capture requires a World View package in the project and worker",
            )
        })
}
