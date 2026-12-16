use acacia_editor_rs::{settings_page, SettingsPage, EditorGui, ui::{UIEventId, UIEventPhase}};
fn log(line: &str) -> Result<(), String> {
    use std::io::Write;
    let mut file = std::fs::OpenOptions::new().create(true).append(true).open(MARKER).map_err(|error| error.to_string())?;
    writeln!(file, "{line}").map_err(|error| error.to_string())
}
#[acacia_script_rs::script::editor::on_code_unloading]
fn unloading() { log("unloading").unwrap(); }
#[derive(Default)]
struct Acme;
#[settings_page("Project/Acme", keywords = ["anvil"])]
impl SettingsPage for Acme {
    fn create_gui(&mut self, gui: &EditorGui<Self>) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        log(&format!("acme:create {}", self.get_value("grid/size")?))?;
        gui.load("assets/editor/Acme.html")?;
        gui.on_action("acme-apply", |page, gui, action| {
            if action.event.what() == (UIEventId::Click, UIEventPhase::End) {
                page.set_value("grid/size", "32")?;
                let presentation = gui.presentation()?.ok_or("The editor UI canvas is not mounted")?;
                if let Some(size) = presentation.find_element("acme-size")? {
                    presentation.set_text(size, &page.get_value("grid/size")?)?;
                }
            }
            Ok(())
        })?;
        Ok(())
    }
    fn on_deactivate(&mut self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        log("acme:deactivate")?;
        Ok(())
    }
}
#[derive(Default)]
struct Other;
#[settings_page("Preferences/Other", scope = "user")]
impl SettingsPage for Other {
    fn create_gui(&mut self, _: &EditorGui<Self>) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        log("other:create")?;
        Ok(())
    }
    fn on_deactivate(&mut self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        log("other:deactivate")?;
        Ok(())
    }
}

#[derive(Default)]
struct Broken;
#[settings_page("Preferences/Broken")]
impl SettingsPage for Broken {
    fn create_gui(&mut self, _: &EditorGui<Self>) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        log("broken:create")?;
        Err("fixture settings GUI failed".into())
    }
    fn on_deactivate(&mut self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        log("broken:deactivate")?;
        Ok(())
    }
}
