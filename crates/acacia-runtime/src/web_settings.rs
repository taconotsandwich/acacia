use acacia_app::SettingsScope;

pub(crate) fn project_setting_identity(path: &str) -> Result<(SettingsScope, String), String> {
    let relative = std::path::Path::new(path);
    if path.is_empty()
        || relative.is_absolute()
        || relative
            .components()
            .any(|component| !matches!(component, std::path::Component::Normal(_)))
    {
        return Err(format!("invalid scoped settings path '{path}'"));
    }

    let mut components = relative.components();
    let settings = components.next().and_then(normal_component);
    let scope = components.next().and_then(normal_component);
    let file_name = components.next().and_then(normal_component);
    if settings != Some("settings") || components.next().is_some() {
        return Err(format!("invalid scoped settings path '{path}'"));
    }
    let scope = match scope {
        Some("project") => SettingsScope::Project,
        Some("player") => SettingsScope::Player,
        _ => return Err(format!("invalid runtime settings scope in '{path}'")),
    };
    let file_name = file_name.ok_or_else(|| format!("invalid project settings path '{path}'"))?;
    let key = file_name
        .strip_suffix(".acaciadata")
        .ok_or_else(|| format!("project settings path '{path}' is not .acaciadata"))?;
    if key.is_empty() {
        return Err(format!("project settings path '{path}' has an empty key"));
    }
    Ok((scope, key.to_string()))
}

fn normal_component<'a>(component: std::path::Component<'a>) -> Option<&'a str> {
    match component {
        std::path::Component::Normal(value) => value.to_str(),
        _ => None,
    }
}

#[cfg(test)]
#[path = "tests/web_settings/mod.rs"]
mod tests;
