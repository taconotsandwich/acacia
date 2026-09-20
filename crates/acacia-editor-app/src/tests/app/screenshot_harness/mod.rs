use super::*;
use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
use slint::platform::{Platform, WindowAdapter};
use slint::Color;
use std::rc::Rc;

struct SwPlatform {
    window: Rc<MinimalSoftwareWindow>,
}

impl Platform for SwPlatform {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
        Ok(self.window.clone())
    }
}

fn s(v: &str) -> slint::SharedString {
    slint::SharedString::from(v)
}

fn write_package_test_project(project: &Path, packages: &[&str]) {
    let enabled = packages
        .iter()
        .map(|package| format!("\"{package}\""))
        .collect::<Vec<_>>()
        .join(", ");
    std::fs::write(
        project.join("acacia.toml"),
        format!(
            r#"[project]
name = "screenshot-package-test"
version = "0.1.0"

[engine]
version = "0.1.0"

[engine.packages]
enabled = [{enabled}]
"#
        ),
    )
    .unwrap();
}

fn model<T: Clone + 'static>(items: Vec<T>) -> slint::ModelRc<T> {
    slint::ModelRc::new(slint::VecModel::from(items))
}

mod build;
mod capture;
mod callback;
mod control_callbacks;
mod controls;
mod editor;
mod fixture;
mod pointer_events;
mod shortcuts;
