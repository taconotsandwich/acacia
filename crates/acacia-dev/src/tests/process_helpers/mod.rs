
use super::*;

#[test]
fn prewarm_log_names_fit_filesystem_component_limits() {
    let (stdout, stderr) = prewarm_log_paths(Path::new("logs"), 0, &"feature ".repeat(100));

    for path in [stdout, stderr] {
        assert!(path.file_name().unwrap().len() <= 255);
    }
}
