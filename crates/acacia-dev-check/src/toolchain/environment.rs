use super::*;
use acacia_dev_support::step_needs::{ENV_NEEDS, validate};

/// JSON keeps probe diagnostics intact while the runner adds selected step ids.
pub(crate) fn check(needs: Vec<String>) -> Result<(), String> {
    validate(&needs)?;
    let root = acacia_dev_support::workspace_root()?;
    let pins = ToolchainPins::load(&root)?;
    let mut failures = Vec::new();
    for need in ["rustc", "just"]
        .into_iter()
        .chain(needs.iter().map(String::as_str))
    {
        if let Err(reason) = check_need(&root, &pins, need) {
            failures
                .push(serde_json::json!({"need": need, "reason": reason, "fix": fix(need, &pins)}));
        }
    }
    println!(
        "{}",
        serde_json::to_string(&failures).map_err(|error| error.to_string())?
    );
    if failures.is_empty() {
        Ok(())
    } else {
        Err("environment requirements are not met".to_owned())
    }
}

fn check_need(root: &Path, pins: &ToolchainPins, need: &str) -> Result<String, String> {
    let version = |tool| probe(root, cargo_version(tool));
    match need {
        "rustc" => check_rustc(
            pins.rust,
            probe(
                root,
                command(
                    std::env::var_os("RUSTC").unwrap_or_else(|| OsString::from("rustc")),
                    &["--version"],
                ),
            ),
        ),
        "just" => check_cargo_executable(
            "just",
            &PINS.just,
            probe(root, command("just", &["--version"])),
        ),
        "sccache" => check_cargo_executable(
            need,
            &PINS.sccache,
            probe(root, command(need, &["--version"])),
        ),
        "mdbook" => check_cargo_executable(
            need,
            &PINS.mdbook,
            probe(root, command(need, &["--version"])),
        ),
        "dotnet" => check_dotnet(pins.dotnet, probe(root, command("dotnet", &["--version"]))),
        "cargo-deny" => check_tool(need, &PINS.cargo_deny, version("deny")),
        "cargo-hack" => check_tool(need, &PINS.cargo_hack, version("hack")),
        "cargo-llvm-cov" => check_tool(need, &PINS.cargo_llvm_cov, version("llvm-cov")),
        "cargo-machete" => check_tool(need, &PINS.cargo_machete, version("machete")),
        "cargo-mutants" => check_tool(need, &PINS.cargo_mutants, version("mutants")),
        "cargo-nextest" => check_tool(need, &pins.nextest, version("nextest")),
        "kani" => check_kani(
            &PINS.kani_verifier,
            acacia_dev_support::kani_setup::require_setup(root, &PINS.kani_verifier)
                .and_then(|()| version("kani")),
        ),
        "miri" => check_miri(
            &PINS.miri_toolchain,
            probe(
                root,
                command(
                    "rustup",
                    &[
                        "component",
                        "list",
                        "--installed",
                        "--toolchain",
                        &PINS.miri_toolchain,
                    ],
                ),
            ),
        ),
        "node" => check_node(probe(root, command("node", &["--version"]))),
        "chrome-for-testing" => {
            check_chrome_for_testing(acacia_chrome_for_testing::chrome_for_testing())
        }
        _ => {
            let name = need
                .strip_prefix("env:")
                .ok_or_else(|| format!("unknown need `{need}`"))?;
            let path = ENV_NEEDS
                .iter()
                .find(|(known, _)| *known == name)
                .ok_or_else(|| format!("unknown need `{need}`"))?
                .1;
            check_env(name, path, std::env::var_os(name))
        }
    }
}

fn check_env(name: &str, path: bool, value: Option<OsString>) -> Result<String, String> {
    let value = value
        .filter(|value| !value.is_empty())
        .ok_or_else(|| format!("{name} is unset or empty"))?;
    if path && !Path::new(&value).exists() {
        return Err(format!(
            "{name} path does not exist: {}",
            Path::new(&value).display()
        ));
    }
    Ok(name.to_owned())
}

fn fix(need: &str, pins: &ToolchainPins) -> String {
    match need {
        "dotnet" => format!(
            "run `just vendor tools` to fetch .NET SDK {} into local/ (global.json disables roll-forward)",
            pins.dotnet
        ),
        "chrome-for-testing" => format!(
            "run `just vendor tools` to fetch Chrome for Testing {} into local/, or set ACACIA_CHROME_FOR_TESTING_PATH to that executable",
            acacia_chrome_for_testing::version()
        ),
        "node" => "run `just vendor tools` to fetch the pinned Node.js into local/".to_owned(),
        _ if need.starts_with("env:") => {
            let name = &need[4..];
            if ENV_NEEDS.contains(&(name, true)) {
                format!("export {name}=<existing media path>")
            } else {
                format!("export {name}=<qualification host name>")
            }
        }
        "rustc" => format!("rustup toolchain install {}", pins.rust),
        "just" => format!("cargo install --locked just --version {}", PINS.just),
        "miri" => format!(
            "rustup toolchain install {} --component miri --component rust-src",
            PINS.miri_toolchain
        ),
        "kani" => format!(
            "cargo install --locked kani-verifier --version {}; cargo kani setup",
            PINS.kani_verifier
        ),
        _ => {
            let pin = match need {
                "cargo-deny" => &PINS.cargo_deny,
                "cargo-hack" => &PINS.cargo_hack,
                "cargo-llvm-cov" => &PINS.cargo_llvm_cov,
                "cargo-machete" => &PINS.cargo_machete,
                "cargo-mutants" => &PINS.cargo_mutants,
                "cargo-nextest" => &pins.nextest,
                "sccache" => &PINS.sccache,
                "mdbook" => &PINS.mdbook,
                _ => return INSTALL_HINT.to_owned(),
            };
            format!("cargo install --locked {need} --version {pin}")
        }
    }
}

#[cfg(test)]
#[path = "../tests/toolchain/environment.rs"]
mod tests;
