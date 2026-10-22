use super::*;

impl InputConfig {
    pub fn build(
        &self,
        _interner: &mut ControlPathInterner,
    ) -> Result<(ActionMapSet, AccessibilityConfig, usize), InputConfigError> {
        let log_capacity = self.log_capacity.unwrap_or(120);

        let mut action_map_set = ActionMapSet::new();
        action_map_set.schemes = self.schemes.clone();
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
                    let source = match (
                        &toml_binding.path,
                        &toml_binding.usage,
                        &toml_binding.composite,
                    ) {
                        (Some(path), None, None) => BindingSource::Simple { path: path.clone() },
                        (None, Some(usage), None) => BindingSource::Usage {
                            usage: usage.clone(),
                        },
                        (None, None, Some(composite_name)) => BindingSource::Composite(
                            parse_composite(composite_name, toml_binding.parts.as_ref())?,
                        ),
                        (None, None, None) => return Err(InputConfigError::EmptyBinding),
                        _ => return Err(InputConfigError::AmbiguousBinding),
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
                        id: toml_binding.id.clone(),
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
        if self.project_settings {
            action_map_set.validate_schemes()?;
        }

        let accessibility_config = crate::accessibility::resolve_authored_accessibility(
            &self.authored_accessibility()?,
            &action_map_set,
        );

        Ok((action_map_set, accessibility_config, log_capacity))
    }
    pub(crate) fn authored_accessibility(
        &self,
    ) -> Result<crate::accessibility::AuthoredAccessibility, InputConfigError> {
        let mut result = crate::accessibility::AuthoredAccessibility::default();
        if let Some(accessibility) = &self.accessibility {
            for (map, actions) in &accessibility.overrides {
                for (action, settings) in actions {
                    result.insert(
                        format!("{map}/{action}"),
                        parse_accessibility_mode(&settings.mode)?,
                    );
                }
            }
        }
        Ok(result)
    }
}
