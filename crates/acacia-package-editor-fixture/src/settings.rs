//! The settings page of the host's settings page test: its GUI loads the
//! project's `LiveSettings.html` and asks for one repaint.

use acacia_editor_rs::{EditorGui, SettingsPage, settings_page};

#[derive(Default)]
struct LiveSettings;

#[settings_page("Fixture/Live Settings")]
impl SettingsPage for LiveSettings {
    fn create_gui(&mut self, gui: &EditorGui<Self>) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        gui.load("assets/editor/LiveSettings.html")?;
        gui.request_repaint()?;
        Ok(())
    }
}
