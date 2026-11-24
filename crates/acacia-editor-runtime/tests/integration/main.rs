// Each module builds only with the features it needs, so a step that turns on
// a module's packages alone compiles no other package's tests.

// What a video surface actually puts on screen, read back from the GPU.
#[cfg(all(
    feature = "editor-package-acacia-rendering",
    feature = "editor-package-acacia-video"
))]
mod video_presentation;

// The live audio service of a real Play session.
#[cfg(all(
    feature = "editor-package-acacia-audio",
    feature = "editor-package-acacia-editor",
    feature = "editor-package-acacia-rendering",
    feature = "editor-package-acacia-video"
))]
mod audio_live;

// The inspection providers the image's packages link, read through the
// registry a play child serves them from.
#[cfg(feature = "editor-package-acacia-editor")]
mod inspection;
