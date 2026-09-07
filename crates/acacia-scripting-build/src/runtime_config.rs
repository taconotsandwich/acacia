use std::io;
use std::path::Path;

pub fn retain_coreclr_runtime_config(
    scripts_dir: &Path,
    entry_assembly: Option<&str>,
) -> io::Result<()> {
    if let Some(stem) = entry_assembly {
        let config = scripts_dir.join(format!("{stem}.runtimeconfig.json"));
        if !config.is_file() {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                format!(
                    "CoreCLR entry runtime configuration is missing: {}",
                    config.display()
                ),
            ));
        }
    }
    for entry in std::fs::read_dir(scripts_dir)? {
        let entry = entry?;
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        let stem = name
            .strip_suffix(".runtimeconfig.json")
            .or_else(|| name.strip_suffix(".runtimeconfig.dev.json"));
        if stem.is_some() && stem != entry_assembly {
            std::fs::remove_file(entry.path())?;
        }
    }
    Ok(())
}
