use std::path::Path;

fn preparation_only() -> Result<(), String> {
    if std::env::var_os("ACACIA_BENCH_RUN").is_some() {
        return Err("editor project fixtures must be prepared before benchmark execution".into());
    }
    Ok(())
}

pub fn prepare_project(project: &Path) -> Result<(), String> {
    crate::initialize_editor_registry();
    preparation_only()?;
    let (_, session) = acacia_editor_host::project_init::open_project(project)
        .map_err(|error| error.to_string())?;
    let imports = session
        .project_import_service()
        .map_err(|error| error.to_string())?;
    imports.import_all().map_err(|error| error.to_string())?;
    drop(session);
    imports.shutdown().map_err(|error| error.to_string())?;
    std::fs::write(
        project.join(".acacia-benchmark-prepared"),
        b"editor-project-v1\n",
    )
    .map_err(|error| error.to_string())
}

pub fn require_project(project: &Path) -> Result<(), String> {
    if !project.is_absolute()
        || !project.join("acacia.toml").is_file()
        || std::fs::read(project.join(".acacia-benchmark-prepared"))
            .map_err(|error| error.to_string())?
            != b"editor-project-v1\n"
    {
        return Err("the editor project fixture was not prepared".into());
    }
    Ok(())
}
