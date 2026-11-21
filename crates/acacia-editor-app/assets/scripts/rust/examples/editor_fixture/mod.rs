use std::path::Path;

fn preparation_only() -> Result<(), String> {
    if std::env::var_os("ACACIA_BENCH_RUN").is_some() {
        return Err("editor project fixtures must be prepared before benchmark execution".into());
    }
    Ok(())
}

pub fn stage_project(source: &Path, destination: &Path) -> Result<(), String> {
    preparation_only()?;
    let source = source.canonicalize().map_err(|error| error.to_string())?;
    if !source.join("acacia.toml").is_file()
        || !destination.is_absolute()
        || destination.exists()
        || destination.starts_with(&source)
    {
        return Err(
            "project staging requires a project and a fresh external absolute directory".into(),
        );
    }
    copy_directory(&source, destination)?;
    prepare_project(destination)
}

fn copy_directory(source: &Path, destination: &Path) -> Result<(), String> {
    std::fs::create_dir_all(destination).map_err(|error| error.to_string())?;
    for entry in std::fs::read_dir(source).map_err(|error| error.to_string())? {
        let entry = entry.map_err(|error| error.to_string())?;
        if entry.file_name() == ".git" || entry.file_name() == "target" {
            continue;
        }
        let kind = entry.file_type().map_err(|error| error.to_string())?;
        let output = destination.join(entry.file_name());
        if kind.is_dir() {
            copy_directory(&entry.path(), &output)?;
        } else if kind.is_file() {
            std::fs::copy(entry.path(), output).map_err(|error| error.to_string())?;
        } else {
            return Err(format!(
                "project fixture contains an unsupported file: {}",
                entry.path().display()
            ));
        }
    }
    Ok(())
}

pub fn prepare_project(project: &Path) -> Result<(), String> {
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
