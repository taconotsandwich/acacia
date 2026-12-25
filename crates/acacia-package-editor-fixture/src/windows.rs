//! The editor windows of the host's window tests. Their calls log to
//! `calls.txt`, and the project's `window-control` file makes them fail or
//! open at startup.

use acacia_editor_rs::{
    EditorGui, EditorWindow, EditorWindows, WindowHandle, editor_window, menu_item, on_code_loaded,
};

use crate::record::{read, record};

fn control() -> String {
    read("window-control")
}

fn window_record(name: &str, value: i32) {
    record(&format!("window.{name}:{value}"));
}

struct Palette {
    counter: i32,
}

impl Default for Palette {
    fn default() -> Self {
        window_record("construct", 0);
        Self { counter: 0 }
    }
}

#[editor_window(id = "fixture.window", title = "Rust Window", instances = "Multiple", fields = [counter])]
impl EditorWindow for Palette {
    fn on_enable(&mut self, window: &WindowHandle) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        window_record("enable", self.counter);
        window
            .properties_mut()?
            .set_update_interval(std::time::Duration::from_millis(25))?;
        if control() == "enable-close" {
            window.close()?;
        }
        Ok(())
    }

    fn create_gui(&mut self, gui: &EditorGui<Self>) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        window_record("gui", self.counter);
        if control() == "gui" {
            return Err("fixture GUI failed".into());
        }
        gui.load("assets/editor/Palette.html")?;
        Ok(())
    }

    fn on_update(&mut self, _: &WindowHandle) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.counter += 1;
        window_record("update", self.counter);
        Ok(())
    }

    fn on_focus(&mut self, _: &WindowHandle) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        window_record("focus", self.counter);
        Ok(())
    }

    fn on_lost_focus(&mut self, _: &WindowHandle) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        window_record("lost", self.counter);
        Ok(())
    }

    fn on_became_visible(&mut self, _: &WindowHandle) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        window_record("visible", self.counter);
        Ok(())
    }

    fn on_became_invisible(&mut self, _: &WindowHandle) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        window_record("invisible", self.counter);
        Ok(())
    }

    fn on_selection_changed(&mut self, _: &WindowHandle) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        window_record("selection", self.counter);
        Ok(())
    }

    fn on_hierarchy_changed(&mut self, _: &WindowHandle) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        window_record("hierarchy", self.counter);
        Ok(())
    }

    fn on_project_changed(&mut self, _: &WindowHandle) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        window_record("project", self.counter);
        Ok(())
    }

    fn save_changes(&mut self, window: &WindowHandle) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        window_record("save", self.counter);
        if control() == "save" {
            return Err("fixture save failed".into());
        }
        window.properties_mut()?.has_unsaved_changes = false;
        Ok(())
    }

    fn discard_changes(&mut self, window: &WindowHandle) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        window_record("discard", self.counter);
        window.properties_mut()?.has_unsaved_changes = false;
        Ok(())
    }

    fn on_disable(&mut self, _: &WindowHandle) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        window_record("disable", self.counter);
        self.counter += 1000;
        Ok(())
    }

    fn on_closed(&mut self, _: &WindowHandle) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        window_record("closed", self.counter);
        Ok(())
    }
}

#[derive(Default)]
struct Capture;

#[editor_window(id = "fixture.capture")]
impl EditorWindow for Capture {
    fn capture_fields(&mut self) -> Result<Vec<u8>, Box<dyn std::error::Error + Send + Sync>> {
        if control() == "capture" {
            Err("fixture capture refused".into())
        } else {
            Ok(acacia_editor_rs::__private::capture_window(|_, _| Ok(()))?)
        }
    }
}

/// A window that only opens in a native window of its own, so a failed
/// native window leaves it no dock home to fall back to.
#[derive(Default)]
struct Floating;

#[editor_window(id = "fixture.floating", title = "Floating Window", dock = "Floating")]
impl EditorWindow for Floating {
    fn on_disable(&mut self, _: &WindowHandle) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        record("floating.disable");
        Ok(())
    }
}

#[menu_item("Fixture/Dirty Window")]
fn dirty_window() {
    EditorWindows::open::<Palette>()
        .unwrap()
        .properties_mut()
        .unwrap()
        .has_unsaved_changes = true;
}

#[menu_item("Fixture/New Window")]
fn new_window() {
    EditorWindows::open_new::<Palette>().unwrap();
}

#[on_code_loaded]
fn open_during_startup() {
    if control() == "startup-open" {
        EditorWindows::open::<Palette>().unwrap();
    }
}
