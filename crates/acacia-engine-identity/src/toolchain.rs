use std::{
    ffi::OsStr,
    format, fs, io,
    path::Path,
    process::Command,
    string::{String, ToString},
};

pub fn configure(command: &mut Command, engine_root: &Path) -> Result<(), String> {
    configure_with_environment(
        command,
        engine_root,
        std::env::var_os("RUSTUP_TOOLCHAIN").is_some(),
    )
}

fn configure_with_environment(
    command: &mut Command,
    engine_root: &Path,
    inherited: bool,
) -> Result<(), String> {
    if inherited
        || command
            .get_envs()
            .any(|(key, _)| key == OsStr::new("RUSTUP_TOOLCHAIN"))
    {
        return Ok(());
    }
    // Match rustup's precedence when both spellings are present.
    for name in ["rust-toolchain", "rust-toolchain.toml"] {
        let path = engine_root.join(name);
        let contents = match fs::read_to_string(&path) {
            Ok(contents) => contents,
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(error) => return Err(format!("read {}: {error}", path.display())),
        };
        let channel = channel(&contents, name == "rust-toolchain")
            .map_err(|error| format!("read {}: {error}", path.display()))?;
        command.env("RUSTUP_TOOLCHAIN", channel);
        break;
    }
    Ok(())
}

fn channel(contents: &str, legacy: bool) -> Result<String, String> {
    let contents = contents.trim();
    if legacy && !contents.starts_with('[') && !contents.is_empty() && !contents.contains('\n') {
        return Ok(contents.into());
    }
    let value: toml::Value = toml::from_str(contents).map_err(|error| error.to_string())?;
    value
        .get("toolchain")
        .and_then(|toolchain| toolchain.get("channel"))
        .and_then(toml::Value::as_str)
        .filter(|channel| !channel.is_empty())
        .map(String::from)
        .ok_or_else(|| "toolchain file must declare a nonempty toolchain.channel".into())
}

#[cfg(test)]
#[path = "tests/toolchain.rs"]
mod tests;
