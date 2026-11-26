// Each module builds only with the features it needs, so a step that turns on
// a module's packages alone compiles no other package's tests.

// What a video surface actually puts on screen, read back from the GPU.
#[cfg(feature = "editor-package-acacia-video")]
mod video_presentation;
