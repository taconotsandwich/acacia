use std::{
    collections::BTreeSet,
    process::{Command, ExitCode},
};

pub(super) fn run(arguments: &[String]) -> Result<ExitCode, String> {
    let (printing, arguments) = match arguments.split_first() {
        Some((option, rest)) if option == "--print-command" => (true, rest),
        _ => (false, arguments),
    };
    if arguments.is_empty() {
        return Err("with-benchmark-features requires a command".into());
    }
    let separator = arguments
        .iter()
        .position(|argument| argument == "--")
        .unwrap_or(arguments.len());
    let cargo = &arguments[..separator];
    let mut packages = BTreeSet::new();
    let mut existing = BTreeSet::new();
    for (index, argument) in cargo.iter().enumerate() {
        match argument.as_str() {
            "-p" | "--package" => {
                let package = cargo
                    .get(index + 1)
                    .ok_or_else(|| format!("{argument} requires a package"))?;
                packages.insert(package.clone());
            }
            "--features" => {
                let features = cargo.get(index + 1).ok_or("--features requires a value")?;
                existing.extend(
                    features
                        .split([',', ' '])
                        .filter(|feature| !feature.is_empty())
                        .map(str::to_owned),
                );
            }
            _ => {
                if let Some(package) = argument.strip_prefix("--package=") {
                    packages.insert(package.to_owned());
                }
                if let Some(features) = argument.strip_prefix("--features=") {
                    existing.extend(
                        features
                            .split([',', ' '])
                            .filter(|feature| !feature.is_empty())
                            .map(str::to_owned),
                    );
                }
            }
        }
    }
    let features = super::benchmark_features(&packages.into_iter().collect::<Vec<_>>())?;
    let mut expanded = cargo.to_vec();
    for feature in features.difference(&existing) {
        expanded.extend(["--features".into(), feature.clone()]);
    }
    expanded.extend_from_slice(&arguments[separator..]);
    if printing {
        let json = serde_json::to_string(&expanded).map_err(|error| error.to_string())?;
        println!("{json}");
        return Ok(ExitCode::SUCCESS);
    }
    let status = Command::new(&expanded[0])
        .args(&expanded[1..])
        .status()
        .map_err(|error| format!("run benchmark-feature command {}: {error}", expanded[0]))?;
    Ok(ExitCode::from(
        status
            .code()
            .and_then(|code| u8::try_from(code).ok())
            .unwrap_or(1),
    ))
}
