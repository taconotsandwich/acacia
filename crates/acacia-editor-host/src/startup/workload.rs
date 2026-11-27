use std::path::Path;

pub fn prepare_fixture(destination: &Path) -> Result<(), String> {
    if !destination.is_absolute() || destination.exists() {
        return Err("startup preparation requires a fresh absolute directory".into());
    }
    let project = destination.join("project");
    std::fs::create_dir_all(&project).map_err(|error| error.to_string())?;
    std::fs::create_dir_all(destination.join("state")).map_err(|error| error.to_string())?;
    acacia_editor_test_support::projects::write_render_project(&project, "\"acacia-rendering3d\"");
    crate::startup::prepare_editor(&project, true, None, &|_| {}).map_err(|error| error.to_string())?;
    Ok(())
}
