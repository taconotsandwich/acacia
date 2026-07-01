#[cfg(feature = "editor-package-acacia-editor")]
mod control;
#[cfg(feature = "editor-package-acacia-editor")]
mod dock;
#[cfg(feature = "editor-package-acacia-editor")]
mod managed_editor;
#[cfg(feature = "editor-package-acacia-editor")]
mod new_project;
#[cfg(feature = "editor-package-acacia-editor")]
mod thumbnails;
#[cfg(all(
    feature = "editor-package-acacia-editor",
    feature = "editor-package-acacia-render"
))]
mod viewport;
#[cfg(all(
    feature = "editor-package-acacia-editor",
    not(feature = "editor-package-acacia-render")
))]
mod viewport_base;
#[cfg(feature = "editor-package-acacia-editor")]
mod viewport_contract;
#[cfg(all(
    feature = "editor-package-acacia-editor",
    feature = "editor-package-acacia-render"
))]
mod viewport_world;

#[cfg(feature = "editor-package-acacia-editor")]
slint::include_modules!();

#[cfg(feature = "editor-package-acacia-editor")]
mod app;

#[cfg(feature = "editor-package-acacia-editor")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    app::main()
}

#[cfg(not(feature = "editor-package-acacia-editor"))]
fn main() {
    eprintln!(
        "acacia-editor-shell was built without the acacia-editor package; enable editor-package-acacia-editor to run the editor shell."
    );
}
