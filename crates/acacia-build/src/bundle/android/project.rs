use acacia_project::manifest::BundleAndroidSection;
use std::{
    fs, io,
    path::{Component, Path, PathBuf},
};

pub(super) fn activity_name(bundle: &BundleAndroidSection) -> io::Result<&str> {
    let name = bundle
        .activity
        .as_deref()
        .unwrap_or("android.app.NativeActivity");
    if !name.contains('.')
        || !name.split('.').all(|part| {
            let mut bytes = part.bytes();
            bytes
                .next()
                .is_some_and(|byte| byte.is_ascii_alphabetic() || matches!(byte, b'_' | b'$'))
                && bytes.all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'$'))
        })
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "bundle.android.activity must be a fully qualified Java class name",
        ));
    }
    Ok(name)
}

pub(super) fn source_files(
    project: &Path,
    bundle: &BundleAndroidSection,
) -> io::Result<Vec<(PathBuf, PathBuf)>> {
    if bundle.java_sources.is_empty() {
        return Ok(Vec::new());
    }
    let project = project.canonicalize()?;
    bundle
        .java_sources
        .iter()
        .map(|source| {
            let relative = Path::new(source);
            if relative.extension().is_none_or(|extension| extension != "java")
                || !relative
                    .components()
                    .all(|part| matches!(part, Component::Normal(_)))
            {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "Android Java sources must be project-relative .java files without parent components",
                ));
            }
            let canonical = project.join(relative).canonicalize()?;
            if !canonical.starts_with(&project) || !canonical.is_file() {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "Android Java source is not a file inside the project",
                ));
            }
            Ok((canonical, relative.to_path_buf()))
        })
        .collect()
}

pub(super) fn stage_sources(destination: &Path, sources: &[(PathBuf, PathBuf)]) -> io::Result<()> {
    match fs::remove_dir_all(destination) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    for (source, relative) in sources {
        let output = destination.join(relative);
        fs::create_dir_all(output.parent().expect("file within staging directory"))?;
        fs::copy(source, output)?;
    }
    Ok(())
}
