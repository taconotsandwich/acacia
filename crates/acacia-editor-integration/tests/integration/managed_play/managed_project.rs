use std::path::Path;

fn copy_dir_all(src: &Path, dst: &Path) {
    std::fs::create_dir_all(dst).unwrap();
    for entry in std::fs::read_dir(src).unwrap() {
        let entry = entry.unwrap();
        let from = entry.path();
        let to = dst.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_dir_all(&from, &to);
        } else {
            std::fs::copy(&from, &to).unwrap();
        }
    }
}

pub fn stage_scaffold_project(dst: &Path, extra_packages: &[&str]) {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../samples/sample-3d-minimal");
    copy_dir_all(&fixture, dst);
    let manifest_path = acacia_project::manifest::find_project_manifest(dst).expect("find managed test manifest");
    let contents = std::fs::read_to_string(&manifest_path).expect("read managed test manifest");
    let mut manifest = toml::from_str::<toml::Table>(&contents).expect("parse managed test manifest");
    let enabled = manifest
        .get_mut("engine")
        .and_then(toml::Value::as_table_mut)
        .and_then(|engine| engine.get_mut("packages"))
        .and_then(toml::Value::as_table_mut)
        .and_then(|packages| packages.get_mut("enabled"))
        .and_then(toml::Value::as_array_mut)
        .expect("managed test manifest engine.packages.enabled");
    for &package_id in std::iter::once(&"acacia-script-cs").chain(extra_packages) {
        if !enabled.iter().any(|value| value.as_str() == Some(package_id)) {
            enabled.push(toml::Value::String(package_id.to_owned()));
        }
    }
    let graphics = manifest
        .entry("graphics")
        .or_insert_with(|| toml::Value::Table(toml::Table::new()))
        .as_table_mut()
        .expect("managed test manifest graphics table");
    graphics.insert(
        "software_adapter".to_owned(),
        toml::Value::String(crate::manifest_software_adapter().to_owned()),
    );
    std::fs::write(
        manifest_path,
        toml::to_string_pretty(&manifest).expect("serialize managed test manifest"),
    )
    .expect("write managed test manifest");
}
