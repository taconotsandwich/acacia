use super::*;

impl InputConfig {
    pub fn build(
        &self,
        _interner: &mut ControlPathInterner,
    ) -> Result<(ActionMapSet, AccessibilityConfig, usize), InputConfigError> {
        let log_capacity = self.log_capacity.unwrap_or(120);

        // Build control schemes.
        let schemes: Vec<ControlScheme> = self
            .schemes
            .iter()
            .map(|(name, toml_scheme)| ControlScheme {
                name: name.clone(),
                devices: toml_scheme.devices.clone(),
            })
            .collect();

        // Build action maps.
        let mut action_map_set = ActionMapSet::new();
        action_map_set.schemes = schemes;
        action_map_set.active_scheme = self.default_scheme.clone();
        for (name, toml_value_type) in &self.value_types {
            let schema = parse_value_schema(name, toml_value_type)?;
            action_map_set.value_schemas.insert(schema.type_id, schema);
        }

        for (map_name, toml_map) in &self.maps {
            let mut action_map = ActionMap::new(map_name.clone());
            action_map.default = toml_map.default;
            action_map.key = toml_map.id.clone().unwrap_or_else(|| map_name.clone());
            action_map.map_id = crate::MapId::from_key(&action_map.key);

            for (action_name, toml_action) in &toml_map.actions {
                let action_type = parse_action_type(&toml_action.action_type)?;
                let value_type = toml_action
                    .value
                    .as_deref()
                    .map(ActionValueType::from_editor_name)
                    .unwrap_or_else(|| ActionValueType::from_action_type(action_type));
                if let ActionValueType::Custom(name) = &value_type {
                    let type_id = custom_value_type_id(name);
                    if !action_map_set.value_schemas.contains_key(&type_id) {
                        return Err(InputConfigError::UnknownValueType(name.clone()));
                    }
                }

                let key = toml_action
                    .id
                    .clone()
                    .unwrap_or_else(|| format!("{}/{}", action_map.key, action_name));
                let action_id = ActionId::from_key(&key);

                let action_def = ActionDef {
                    name: action_name.clone(),
                    key,
                    action_type,
                    value_type,
                    action_id,
                };
                action_map.actions.insert(action_name.clone(), action_def);

                // Parse bindings for this action.
                let mut bindings: Vec<Binding> = Vec::new();
                for toml_binding in &toml_action.bindings {
                    let source = if let Some(composite_name) = &toml_binding.composite {
                        let composite =
                            parse_composite(composite_name, toml_binding.parts.as_ref())?;
                        BindingSource::Composite(composite)
                    } else if let Some(path) = &toml_binding.path {
                        BindingSource::Simple { path: path.clone() }
                    } else {
                        return Err(InputConfigError::EmptyBinding);
                    };

                    let processors = parse_processors(&toml_binding.processors)?;
                    let scheme = toml_binding.scheme.clone().unwrap_or_default();
                    let interaction = toml_binding
                        .interaction
                        .as_deref()
                        .map(parse_interaction)
                        .transpose()
                        .map_err(InputConfigError::InteractionError)?;

                    bindings.push(Binding {
                        source,
                        scheme,
                        processors,
                        interaction,
                    });
                }

                if !bindings.is_empty() {
                    action_map.bindings.insert(action_id, bindings);
                }
            }

            action_map_set.maps.insert(map_name.clone(), action_map);
        }

        action_map_set.validate_identities()?;

        // Build accessibility config.
        let mut accessibility_config = AccessibilityConfig::default();
        if let Some(toml_accessibility) = &self.accessibility {
            for (map_name, action_overrides) in &toml_accessibility.overrides {
                for (action_name, toml_override) in action_overrides {
                    let action_path = format!("{}/{}", map_name, action_name);
                    if let Some(action_id) = action_map_set.action_id(&action_path) {
                        let mode = parse_accessibility_mode(&toml_override.mode)?;
                        accessibility_config.overrides.insert(action_id, mode);
                    }
                }
            }
        }

        Ok((action_map_set, accessibility_config, log_capacity))
    }
}
