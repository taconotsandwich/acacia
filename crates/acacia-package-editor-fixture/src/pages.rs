//! The settings pages of the editor app's settings tests: the pages their
//! C# twin `pages.cs` declares, and one whose GUI fails. Each page callback
//! and the unload hook log a line to `pages.log`.

use acacia_editor_rs::{EditorGui, SettingsPage, on_code_unloading, settings_page};

use crate::record::append;

fn log(line: &str) {
    append("pages.log", line);
}

#[on_code_unloading]
fn unloading() {
    log("unloading");
}

#[derive(Default)]
struct Acme;

#[settings_page("Project/Acme", keywords = ["anvil"])]
impl SettingsPage for Acme {
    fn create_gui(&mut self, gui: &EditorGui<Self>) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        log(&format!("acme:create {}", self.get_value("grid/size")?));
        gui.load("assets/editor/Acme.html")?;
        gui.on_action("acme-apply", |page, gui, action| {
            if action.event_type() == "click" {
                page.set_value("grid/size", "32")?;
                let doc = gui.document()?.ok_or("The editor UI canvas is not mounted")?;
                if let Some(size) = doc.get_element_by_id("acme-size")? {
                    size.set_text_content(&page.get_value("grid/size")?)?;
                }
            }
            Ok(())
        })?;
        Ok(())
    }

    fn on_deactivate(&mut self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        log("acme:deactivate");
        Ok(())
    }
}

#[derive(Default)]
struct Other;

#[settings_page("Preferences/Other", scope = "user")]
impl SettingsPage for Other {
    fn create_gui(&mut self, _: &EditorGui<Self>) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        log("other:create");
        Ok(())
    }

    fn on_deactivate(&mut self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        log("other:deactivate");
        Ok(())
    }
}

#[derive(Default)]
struct Broken;

#[settings_page("Preferences/Broken")]
impl SettingsPage for Broken {
    fn create_gui(&mut self, _: &EditorGui<Self>) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        log("broken:create");
        Err("fixture settings GUI failed".into())
    }

    fn on_deactivate(&mut self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        log("broken:deactivate");
        Ok(())
    }
}
