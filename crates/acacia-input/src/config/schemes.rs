use super::*;
use acacia_binary::{Table, Value};

/// The keys an input asset defines once its `type` envelope is removed.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AssetConfig {
    log_capacity: Option<usize>,
    simulate_touch: Option<bool>,
    #[serde(default)]
    maps: StdHashMap<String, TomlActionMap>,
    #[serde(default)]
    accessibility: Option<TomlAccessibility>,
    #[serde(rename = "valueTypes", default)]
    value_types: StdHashMap<String, TomlValueType>,
    /// Read by the C# input generator only.
    #[serde(rename = "namespace")]
    _namespace: Option<String>,
}

impl<'de> Deserialize<'de> for InputConfig {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let fields = AssetConfig::deserialize(deserializer)?;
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

/// The keys the project settings `[input]` table defines.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ProjectInput {
    log_capacity: Option<usize>,
    simulate_touch: Option<bool>,
    schemes: Option<Value>,
    accessibility: Option<TomlAccessibility>,
    #[serde(rename = "valueTypes", default)]
    value_types: StdHashMap<String, TomlValueType>,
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
        let input = root
            .get("input")
            .and_then(Value::as_table)
            .cloned()
            .ok_or(InputConfigError::MissingInputSection)?;
        let fields: ProjectInput = acacia_binary::from_value(Value::Table(input))?;
        let mut schemes = Vec::new();
        if let Some(value) = fields.schemes {
            let table = value.as_table().ok_or_else(|| {
                InputConfigError::InvalidSchemes("input.schemes must be a table".into())
            })?;
            let order =
                acacia_app::settings::settings_table_key_order(&root, &["input", "schemes"])
                    .map_err(InputConfigError::InvalidSchemes)?;
            for name in order {
                let scheme: ProjectScheme = acacia_binary::from_value(table[&name].clone())?;
                if name.trim().is_empty()
                    || scheme.requires.iter().any(|name| name.trim().is_empty())
                {
                    return Err(InputConfigError::InvalidSchemes(
                        "scheme and required layout names cannot be empty".into(),
                    ));
                }
                schemes.push(ControlScheme {
                    name,
                    requires: scheme.requires,
                    default: scheme.default,
                });
            }
            if !schemes.is_empty() && schemes.iter().filter(|scheme| scheme.default).count() != 1 {
                return Err(InputConfigError::InvalidSchemes(
                    "declared schemes require exactly one default = true".into(),
                ));
            }
        }
        let mut value_types = fields.value_types;
        if let Some(root_types) = root.get("valueTypes") {
            value_types.extend(acacia_binary::from_value::<
                StdHashMap<String, TomlValueType>,
            >(root_types.clone())?);
        }
        Ok(Self {
            log_capacity: fields.log_capacity,
            simulate_touch: fields.simulate_touch,
            schemes,
            project_settings: true,
            maps: StdHashMap::new(),
            accessibility: fields.accessibility,
            value_types,
        })
    }
}
