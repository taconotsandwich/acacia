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
    let tool = names.iter()
        .find_map(|name| acacia_fs::find_executable_in(name, dirs.iter().map(|dir| dir.as_path())))
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound,
            format!("stripped Linux release packaging requires {target}-objcopy or llvm-objcopy on PATH")))?;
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
mod tests {
    use super::*;

    #[test]
    fn annotation_cleanup_preserves_executable_loading_and_debug_info() {
        let temp = tempfile::tempdir().unwrap();
        let source = temp.path().join("fixture.c");
        let binary = temp.path().join("fixture");
        std::fs::write(&source, "int main(void) { return 0; }\n").unwrap();
        assert!(Command::new("cc")
            .arg("-g")
            .arg(&source)
            .arg("-o")
            .arg(&binary)
            .status()
            .unwrap()
            .success());
        let before = std::fs::metadata(&binary).unwrap().len();
        strip_annotations(
            &binary,
            &format!("{}-unknown-linux-gnu", std::env::consts::ARCH),
        )
        .unwrap();
        assert!(std::fs::metadata(&binary).unwrap().len() < before);
        assert!(Command::new(&binary).status().unwrap().success());
        let sections = Command::new("readelf")
            .arg("-SW")
            .arg(&binary)
            .output()
            .unwrap();
        assert!(sections.status.success());
        let sections = String::from_utf8(sections.stdout).unwrap();
        assert!(sections.contains(".debug_info"));
        for section in [".comment", ".annobin.notes", ".gnu.build.attributes"] {
            assert!(!sections.contains(section));
        }
    }
}
