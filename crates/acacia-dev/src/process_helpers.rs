use std::path::{Path, PathBuf};

#[cfg(unix)]
use std::os::unix::process::ExitStatusExt;

pub(super) fn step_log_paths(log_dir: &Path, index: usize, name: &str) -> (PathBuf, PathBuf) {
    let slug = step_slug(name);
    (
        log_dir.join(format!("{:02}-{slug}.stdout.log", index + 1)),
        log_dir.join(format!("{:02}-{slug}.stderr.log", index + 1)),
    )
}

pub(super) fn step_inventory_path(log_dir: &Path, index: usize, name: &str) -> PathBuf {
    log_dir.join(format!(
        "{:02}-{}.passed-inventory.json",
        index + 1,
        step_slug(name)
    ))
}

pub(super) fn prewarm_log_paths(log_dir: &Path, index: usize, label: &str) -> (PathBuf, PathBuf) {
    let mut slug = step_slug(label);
    slug.truncate(180);
    (
        log_dir.join(format!("prewarm-{:02}-{slug}.stdout.log", index + 1)),
        log_dir.join(format!("prewarm-{:02}-{slug}.stderr.log", index + 1)),
    )
}

fn step_slug(name: &str) -> String {
    let mut slug = String::new();
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
        } else if !slug.ends_with('-') {
            slug.push('-');
        }
    }
    slug.trim_matches('-').to_string()
}

pub(super) fn exit_status_label(status: std::process::ExitStatus) -> String {
    if let Some(code) = status.code() {
        return format!("exit status {code}");
    }
    #[cfg(unix)]
    if let Some(signal) = status.signal() {
        return format!("terminated by signal {signal}");
    }
    "process failed without an exit code".to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prewarm_log_names_fit_filesystem_component_limits() {
        let (stdout, stderr) = prewarm_log_paths(Path::new("logs"), 0, &"feature ".repeat(100));

        for path in [stdout, stderr] {
            assert!(path.file_name().unwrap().len() <= 255);
        }
    }
}
