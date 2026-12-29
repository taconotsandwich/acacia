use std::path::Path;

pub fn enable_csharp_scripting(project_dir: &Path) {
    enable_packages(project_dir, &["acacia-script-cs"]);
}

pub fn enable_packages(project_dir: &Path, package_ids: &[&str]) {
    let manifest_path =
        acacia_project::manifest::find_project_manifest(project_dir).expect("find managed test manifest");
    let contents = std::fs::read_to_string(&manifest_path).expect("read managed test manifest");
    let mut manifest = toml::from_str::<toml::Value>(&contents).expect("parse managed test manifest");
    let enabled = manifest
        .get_mut("engine")
        .and_then(toml::Value::as_table_mut)
        .and_then(|engine| engine.get_mut("packages"))
        .and_then(toml::Value::as_table_mut)
        .and_then(|packages| packages.get_mut("enabled"))
        .and_then(toml::Value::as_array_mut)
        .expect("managed test manifest engine.packages.enabled");
    for &package_id in package_ids {
        if !enabled.iter().any(|value| value.as_str() == Some(package_id)) {
            enabled.push(toml::Value::String(package_id.to_owned()));
        }
    }
    std::fs::write(
        manifest_path,
        toml::to_string_pretty(&manifest).expect("serialize managed test manifest"),
    )
    .expect("write managed test manifest");
}
