use acacia_asset::{AssetRegistry, ManifestOutput};

pub(crate) fn register_outputs(
    registry: &mut AssetRegistry,
    source_path: &str,
    outputs: &[ManifestOutput],
) {
    let mut document: toml::Value = toml::from_str(&registry.to_toml().unwrap()).unwrap();
    let entries = document.get_mut("assets").unwrap().as_array_mut().unwrap();
    let imported = outputs.iter().any(|output| output.subasset.is_some());
    for output in outputs {
        if registry.lookup(output.asset_id).is_some() {
            continue;
        }
        let path = match &output.subasset {
            Some(fragment) => format!("{source_path}#{fragment}"),
            None => source_path.to_owned(),
        };
        let mut entry = toml::Table::from_iter([
            (
                "id".into(),
                toml::Value::String(output.asset_id.to_string()),
            ),
            ("path".into(), toml::Value::String(path.clone())),
            (
                "key".into(),
                toml::Value::String(format!("project://{path}")),
            ),
            (
                "type_name".into(),
                toml::Value::String(output.type_name.clone()),
            ),
        ]);
        if imported && output.subasset.is_none() {
            entry.insert(
                "importer".into(),
                toml::Value::Table(toml::Table::from_iter([
                    (
                        "importer_id".into(),
                        toml::Value::String("test.model".into()),
                    ),
                    ("settings".into(), toml::Value::Table(toml::Table::new())),
                ])),
            );
        }
        entries.push(toml::Value::Table(entry));
    }
    *registry = AssetRegistry::from_toml(&toml::to_string(&document).unwrap()).unwrap();
}
