use super::*;
use acacia_binary::{Table, Value};

#[derive(Deserialize)]
struct AssetConfig {
    log_capacity: Option<usize>,
    simulate_touch: Option<bool>,
    schemes: Option<Value>,
    default_scheme: Option<Value>,
    #[serde(default)]
    maps: StdHashMap<String, TomlActionMap>,
    #[serde(default)]
    accessibility: Option<TomlAccessibility>,
    #[serde(rename = "valueTypes", default)]
    value_types: StdHashMap<String, TomlValueType>,
}

impl<'de> Deserialize<'de> for InputConfig {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let fields = AssetConfig::deserialize(deserializer)?;
        if fields.schemes.is_some() {
            return Err(serde::de::Error::custom(
                "declare control schemes in project settings [input.schemes], not in input assets",
            ));
        }
        if fields.default_scheme.is_some() {
            return Err(serde::de::Error::custom(
                "default_scheme was removed; mark one project scheme default = true",
            ));
        }
        Ok(Self {
            log_capacity: fields.log_capacity,
            simulate_touch: fields.simulate_touch,
            schemes: Vec::new(),
            maps: fields.maps,
            accessibility: fields.accessibility,
            value_types: fields.value_types,
            project_settings: false,
        })
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ProjectScheme {
    requires: Vec<String>,
    #[serde(default)]
    default: bool,
}

impl InputConfig {
    pub(super) fn project_from_table(root: Table) -> Result<Self, InputConfigError> {
        if root.contains_key("default_scheme") {
            return Err(InputConfigError::InvalidSchemes(
                "default_scheme was removed; mark one project scheme default = true".into(),
            ));
        }
        let mut input = root
            .get("input")
            .and_then(Value::as_table)
            .cloned()
            .ok_or(InputConfigError::MissingInputSection)?;
        if input.contains_key("maps") {
            return Err(InputConfigError::SettingsMaps);
        }
        let mut schemes = Vec::new();
        if let Some(value) = input.remove("schemes") {
            let table = value.as_table().ok_or_else(|| {
                InputConfigError::InvalidSchemes("input.schemes must be a table".into())
            })?;
            let order =
                acacia_app::settings::settings_table_key_order(&root, &["input", "schemes"])
                    .map_err(InputConfigError::InvalidSchemes)?;
            for name in order {
                let fields: ProjectScheme = acacia_binary::from_value(table[&name].clone())?;
                if name.trim().is_empty()
                    || fields.requires.iter().any(|name| name.trim().is_empty())
                {
                    return Err(InputConfigError::InvalidSchemes(
                        "scheme and required layout names cannot be empty".into(),
                    ));
                }
                schemes.push(ControlScheme {
                    name,
                    requires: fields.requires,
                    default: fields.default,
                });
            }
            if !schemes.is_empty() && schemes.iter().filter(|scheme| scheme.default).count() != 1 {
                return Err(InputConfigError::InvalidSchemes(
                    "declared schemes require exactly one default = true".into(),
                ));
            }
        }
        let mut config: Self = acacia_binary::from_value(Value::Table(input))?;
        config.project_settings = true;
        config.schemes = schemes;
        if let Some(value_types) = root.get("valueTypes") {
            config.value_types.extend(acacia_binary::from_value::<
                StdHashMap<String, TomlValueType>,
            >(value_types.clone())?);
        }
        Ok(config)
    }
}
