use std::path::Path;

pub fn enable_csharp_scripting(project_dir: &Path) {
    let manifest_path = project_dir.join("test-project.acaprj");
    let contents = std::fs::read_to_string(&manifest_path).expect("read managed test manifest");
    let mut manifest =
        toml::from_str::<toml::Value>(&contents).expect("parse managed test manifest");
    let enabled = manifest
        .get_mut("engine")
        .and_then(toml::Value::as_table_mut)
        .and_then(|engine| engine.get_mut("packages"))
        .and_then(toml::Value::as_table_mut)
        .and_then(|packages| packages.get_mut("enabled"))
        .and_then(toml::Value::as_array_mut)
        .expect("managed test manifest engine.packages.enabled");
    if !enabled
        .iter()
        .any(|value| value.as_str() == Some("acacia-script-cs"))
    {
        enabled.push(toml::Value::String("acacia-script-cs".to_owned()));
    }
    std::fs::write(
        manifest_path,
        toml::to_string_pretty(&manifest).expect("serialize managed test manifest"),
    )
    .expect("write managed test manifest");
}
