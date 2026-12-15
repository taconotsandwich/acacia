use std::path::Path;

#[derive(Debug, thiserror::Error)]
pub enum StartupFixtureError {
    #[error("startup preparation requires a fresh absolute directory")]
    InvalidDestination,

    #[error(transparent)]
    Io(#[from] std::io::Error),

    #[error(transparent)]
    Prepare(#[from] crate::startup::EditorStartupError),
}

pub fn prepare_fixture(destination: &Path) -> Result<(), StartupFixtureError> {
    if !destination.is_absolute() || destination.exists() {
        return Err(StartupFixtureError::InvalidDestination);
    }
    let project = destination.join("project");
    std::fs::create_dir_all(&project)?;
    std::fs::create_dir_all(destination.join("state"))?;
    acacia_editor_test_support::projects::write_render_project(&project, "\"acacia-rendering3d\"");
    crate::startup::prepare_editor(&project, true, None, &|_| {})?;
    Ok(())
}
