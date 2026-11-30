use std::{io, path::Path, process::Command};

pub(super) fn strip_annotations(executable: &Path, target: &str) -> io::Result<()> {
    let dirs = std::env::var_os("PATH")
        .map(|paths| std::env::split_paths(&paths).collect::<Vec<_>>())
        .unwrap_or_default();
    let mut names = vec![
        format!("{target}-objcopy"),
        format!("{}-objcopy", target.replace("-unknown-", "-")),
        "llvm-objcopy".to_owned(),
    ];
    if cfg!(target_os = "linux") {
        names.push("objcopy".to_owned());
    }
    let tool = names
        .iter()
        .find_map(|name| acacia_fs::find_executable_in(name, dirs.iter().map(|dir| dir.as_path())))
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotFound,
                format!("stripped Linux release packaging requires {target}-objcopy or llvm-objcopy on PATH"),
            )
        })?;
    let output = Command::new(&tool)
        .args([
            "--remove-section=.comment",
            "--remove-section=.annobin.notes",
            "--remove-section=.gnu.build.attributes",
        ])
        .arg(executable)
        .output()?;
    if !output.status.success() {
        return Err(io::Error::other(format!(
            "{} failed to clean Linux release annotations: {}",
            tool.display(),
            String::from_utf8_lossy(&output.stderr)
        )));
    }
    Ok(())
}

#[cfg(all(test, target_os = "linux"))]
#[path = "../../tests/bundle/desktop/linux/mod.rs"]
mod tests;
