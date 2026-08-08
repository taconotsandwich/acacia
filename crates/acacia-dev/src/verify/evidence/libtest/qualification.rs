use super::{
    super::{CargoTestTarget, LibtestSuite},
    error::LibtestError,
    TestStatus,
};

struct RawSuiteIdentity {
    target: String,
    runner: String,
}

pub(super) fn parse_suite_identities(
    stderr: &str,
    requirements: &[LibtestSuite],
) -> Result<Vec<String>, LibtestError> {
    let mut identities = Vec::new();
    for line in stderr.lines().map(str::trim) {
        let raw = if let Some(body) = line.strip_prefix("Running ") {
            let (descriptor, executable) = body.rsplit_once(" (").ok_or_else(|| {
                LibtestError::malformed(format!("malformed cargo test target announcement: {line}"))
            })?;
            let executable = executable.strip_suffix(')').ok_or_else(|| {
                LibtestError::malformed(format!(
                    "malformed cargo test target executable announcement: {line}"
                ))
            })?;
            Some(RawSuiteIdentity {
                target: parse_running_target(descriptor)?,
                runner: runner_target_name(executable)?,
            })
        } else {
            line.strip_prefix("Doc-tests ")
                .map(|name| RawSuiteIdentity {
                    target: format!("doc-tests:{name}"),
                    runner: name.to_string(),
                })
        };
        if let Some(raw) = raw {
            let identity = resolve_suite_identity(&raw, requirements)?;
            if identities.contains(&identity) {
                return Err(LibtestError::malformed(format!(
                    "cargo announced test target `{identity}` more than once"
                )));
            }
            identities.push(identity);
        }
    }
    Ok(identities)
}

fn parse_running_target(descriptor: &str) -> Result<String, LibtestError> {
    let normalized = descriptor.replace('\\', "/");
    let source = normalized
        .strip_prefix("unittests ")
        .unwrap_or(normalized.as_str());
    if source == "src/lib.rs" {
        return Ok("lib".to_string());
    }
    if source == "src/main.rs" {
        return Ok("bin:<main>".to_string());
    }
    if let Some(name) = source.strip_prefix("src/bin/").and_then(rust_target_name) {
        return Ok(format!("bin:{name}"));
    }
    if let Some(name) = source.strip_prefix("tests/").and_then(rust_target_name) {
        return Ok(format!("test:{name}"));
    }
    if let Some(name) = source.strip_prefix("examples/").and_then(rust_target_name) {
        return Ok(format!("example:{name}"));
    }
    Err(LibtestError::malformed(format!(
        "unrecognized cargo test target announcement `{descriptor}`"
    )))
}

fn runner_target_name(executable: &str) -> Result<String, LibtestError> {
    let normalized = executable.replace('\\', "/");
    let file_name = std::path::Path::new(&normalized)
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| {
            LibtestError::malformed(format!(
                "malformed cargo test executable path `{executable}`"
            ))
        })?;
    let name = file_name.strip_suffix(".exe").unwrap_or(file_name);
    let target = name
        .rsplit_once('-')
        .filter(|(_, hash)| {
            hash.len() >= 8 && hash.chars().all(|character| character.is_ascii_hexdigit())
        })
        .map_or(name, |(target, _)| target);
    if target.is_empty() {
        Err(LibtestError::malformed(format!(
            "malformed cargo test executable target `{name}`"
        )))
    } else {
        Ok(target.to_string())
    }
}

fn resolve_suite_identity(
    raw: &RawSuiteIdentity,
    requirements: &[LibtestSuite],
) -> Result<String, LibtestError> {
    let matches = requirements
        .iter()
        .filter(|requirement| target_matches(raw, requirement))
        .collect::<Vec<_>>();
    match matches.as_slice() {
        [requirement] => Ok(requirement.descriptor()),
        [] if requirements.is_empty() => Ok(format!("{}:{}", raw.runner, raw.target)),
        [] => Ok(format!("<unexpected:{}>:{}", raw.runner, raw.target)),
        _ => Err(LibtestError::policy_mismatch(format!(
            "cargo test target `{}` from runner `{}` is ambiguous across expected packages",
            raw.target, raw.runner
        ))),
    }
}

fn target_matches(raw: &RawSuiteIdentity, requirement: &LibtestSuite) -> bool {
    match requirement.target {
        CargoTestTarget::Lib => {
            raw.target == "lib" && raw.runner == requirement.package.replace('-', "_")
        }
        CargoTestTarget::Bin(name) => {
            (raw.target == "bin:<main>"
                || raw.target == format!("bin:{name}")
                || raw.target == format!("bin:{}", name.replace('-', "_")))
                && raw.runner == name.replace('-', "_")
        }
        CargoTestTarget::IntegrationTest(name) => {
            (raw.target == requirement.target.descriptor()
                || raw.target == format!("test:{}", name.replace('-', "_")))
                && raw.runner == name.replace('-', "_")
        }
        CargoTestTarget::DocTests(name) => {
            raw.target == requirement.target.descriptor() && raw.runner == name.replace('-', "_")
        }
        CargoTestTarget::Default => false,
    }
}

fn rust_target_name(source: &str) -> Option<&str> {
    source
        .strip_suffix("/main.rs")
        .or_else(|| source.strip_suffix(".rs"))
        .filter(|name| !name.is_empty() && !name.contains('/'))
}

pub(super) fn require_passed_statuses<'a>(
    required: &str,
    statuses: &[TestStatus],
    discovered: impl Iterator<Item = &'a str>,
) -> Result<(), LibtestError> {
    match statuses {
        [] => Err(LibtestError::policy_mismatch(missing_required_message(
            required, discovered,
        ))),
        statuses if statuses.contains(&TestStatus::Failed) => Err(LibtestError::red(format!(
            "required libtest `{required}` failed"
        ))),
        statuses if statuses.contains(&TestStatus::Ignored) => Err(LibtestError::policy_mismatch(
            format!("required libtest `{required}` was ignored"),
        )),
        _ => Ok(()),
    }
}

fn missing_required_message<'a>(
    required: &str,
    discovered: impl Iterator<Item = &'a str>,
) -> String {
    let mut nearest = discovered
        .map(|name| (levenshtein(required, name), name))
        .collect::<Vec<_>>();
    nearest.sort_unstable();
    nearest.truncate(3);

    let message = format!("required libtest `{required}` was not discovered");
    if nearest.is_empty() {
        return message;
    }
    let suggestions = nearest
        .into_iter()
        .map(|(_, name)| format!("`{name}`"))
        .collect::<Vec<_>>()
        .join(", ");
    format!("{message}; nearest discovered names: {suggestions}")
}

fn levenshtein(left: &str, right: &str) -> usize {
    let right = right.chars().collect::<Vec<_>>();
    let mut distances = (0..=right.len()).collect::<Vec<_>>();
    for (left_index, left_character) in left.chars().enumerate() {
        let mut diagonal = distances[0];
        distances[0] = left_index + 1;
        for (right_index, right_character) in right.iter().enumerate() {
            let above = distances[right_index + 1];
            distances[right_index + 1] = if left_character == *right_character {
                diagonal
            } else {
                1 + diagonal.min(above).min(distances[right_index])
            };
            diagonal = above;
        }
    }
    distances[right.len()]
}

#[cfg(test)]
mod tests {
    use super::require_passed_statuses;

    #[test]
    fn renamed_required_test_suggests_its_original_name() {
        let discovered = ["module::original_behavior", "completely_different", "z"];
        let error =
            require_passed_statuses("module::renamed_behavior", &[], discovered.into_iter())
                .expect_err("renamed required test should be missing");
        let message = error.to_string();

        assert!(
            message.contains("nearest discovered names: `module::original_behavior`"),
            "unexpected diagnostic: {error}"
        );
    }
}
