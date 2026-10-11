//! The parts of `just --dump --dump-format json` the catalog reads.

use std::{collections::BTreeMap, path::Path, process::Command};

use serde::Deserialize;
use serde_json::Value;

use crate::process::{run_captured_command, VERIFIER_HELPER_TIMEOUT};

use super::EnvValue;

const METADATA_KEYS: &[&str] = &[
    "id",
    "timeout",
    "host",
    "probe",
    "resource",
    "kind",
    "optional",
    "exclusive",
    "rows",
];

#[derive(Deserialize)]
pub(super) struct Dump {
    modules: BTreeMap<String, Module>,
}

#[derive(Deserialize)]
pub(super) struct Module {
    /// By name, which is the order `just --summary` lists them in.
    pub(super) recipes: BTreeMap<String, Recipe>,
    modules: BTreeMap<String, Module>,
}

#[derive(Deserialize)]
pub(super) struct Recipe {
    attributes: Vec<Value>,
    body: Vec<Vec<Value>>,
    pub(super) dependencies: Vec<Dependency>,
    parameters: Vec<Value>,
    /// How many of `dependencies` run before the body.
    pub(super) priors: usize,
    private: bool,
    shebang: bool,
}

#[derive(Deserialize)]
pub(super) struct Dependency {
    pub(super) arguments: Vec<Value>,
    pub(super) recipe: String,
}

/// A recipe's attributes, in the order the dump lists them.
pub(super) struct Attributes {
    pub(super) env: Vec<(String, Value)>,
    pub(super) groups: Vec<String>,
    pub(super) metadata: BTreeMap<String, String>,
}

pub(super) fn read(root: &Path) -> Result<Dump, String> {
    let mut command = Command::new("just");
    command
        .arg("--justfile")
        .arg(root.join("justfile"))
        .args(["--dump", "--dump-format", "json"]);
    let output = run_captured_command(&mut command, None, VERIFIER_HELPER_TIMEOUT)
        .map_err(|error| format!("read the just verifier catalog: {error}"))?;
    if !output.status.success() {
        return Err(format!(
            "read the just verifier catalog: just --dump failed with {}: {}",
            output.status,
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    serde_json::from_slice(&output.stdout)
        .map_err(|error| format!("read the just verifier catalog: {error}"))
}

impl Dump {
    pub(super) fn verify_module(&self) -> Result<&Module, String> {
        let module = self
            .modules
            .get("verify")
            .ok_or_else(|| "the justfile has no `verify` module".to_owned())?;
        if let Some(name) = module.modules.keys().next() {
            return Err(format!(
                "the `verify` module has a submodule `{name}`; steps live in `verify` itself"
            ));
        }
        Ok(module)
    }
}

impl Recipe {
    /// Rejects what the step runner does not run: private, shebang and
    /// parameterized recipes.
    pub(super) fn check_plain(&self, what: &str) -> Result<(), String> {
        if self.private {
            return Err(format!("{what}: steps and rows recipes are public"));
        }
        if self.shebang {
            return Err(format!("{what}: shebang recipes are not supported"));
        }
        if !self.parameters.is_empty() {
            return Err(format!("{what}: steps and rows recipes take no parameters"));
        }
        Ok(())
    }

    pub(super) fn lines(&self, what: &str) -> Result<Vec<&str>, String> {
        self.body
            .iter()
            .map(|line| match line.as_slice() {
                [Value::String(text)] => Ok(text.as_str()),
                _ => Err(format!(
                    "{what}: a body line is plain text, without interpolation"
                )),
            })
            .collect()
    }
}

pub(super) fn attributes(name: &str, recipe: &Recipe) -> Result<Attributes, String> {
    let what = format!("recipe `verify::{name}`");
    let mut attributes = Attributes {
        env: Vec::new(),
        groups: Vec::new(),
        metadata: BTreeMap::new(),
    };
    for attribute in &recipe.attributes {
        let unsupported = || format!("{what}: unsupported attribute {attribute}");
        let Some((key, value)) = attribute
            .as_object()
            .filter(|object| object.len() == 1)
            .and_then(|object| object.iter().next())
        else {
            return Err(unsupported());
        };
        match (key.as_str(), value) {
            ("env", Value::Array(pair)) => {
                let [Value::String(key), value] = pair.as_slice() else {
                    return Err(unsupported());
                };
                if attributes.env.iter().any(|(name, _)| name == key) {
                    return Err(format!("{what}: env `{key}` is given twice"));
                }
                attributes.env.push((key.clone(), value.clone()));
            }
            ("group", Value::String(group)) => attributes.groups.push(group.clone()),
            ("metadata", Value::Array(entries)) => {
                for entry in entries {
                    let Some((key, value)) = entry.as_str().and_then(|entry| entry.split_once('='))
                    else {
                        return Err(format!("{what}: metadata {entry} is not `key=value`"));
                    };
                    if !METADATA_KEYS.contains(&key) {
                        return Err(format!("{what}: unknown metadata key `{key}`"));
                    }
                    if attributes
                        .metadata
                        .insert(key.to_owned(), value.to_owned())
                        .is_some()
                    {
                        return Err(format!("{what}: metadata key `{key}` is given twice"));
                    }
                }
            }
            _ => return Err(unsupported()),
        }
    }
    Ok(attributes)
}

/// A literal, a path under the justfile's directory, or an `if` on the host
/// operating system between those.
pub(super) fn env_value(what: &str, key: &str, value: &Value) -> Result<EnvValue, String> {
    evaluate(value).ok_or_else(|| {
        format!("{what}: env `{key}` is neither a literal nor a path under the workspace")
    })
}

fn evaluate(value: &Value) -> Option<EnvValue> {
    match value {
        Value::String(text) => Some(EnvValue::Literal(text.clone())),
        Value::Array(expression) => match expression.as_slice() {
            [Value::String(join), directory, Value::String(path)]
                if join == "join" && is_call(directory, "justfile_directory") =>
            {
                Some(EnvValue::Workspace(path.clone()))
            }
            [Value::String(conditional), condition, then, otherwise] if conditional == "if" => {
                if host_condition(condition)? {
                    evaluate(then)
                } else {
                    evaluate(otherwise)
                }
            }
            _ => None,
        },
        _ => None,
    }
}

fn host_condition(condition: &Value) -> Option<bool> {
    let [Value::String(operator), call, Value::String(os)] = condition.as_array()?.as_slice()
    else {
        return None;
    };
    if !is_call(call, "os") {
        return None;
    }
    match operator.as_str() {
        "==" => Some(std::env::consts::OS == os),
        "!=" => Some(std::env::consts::OS != os),
        _ => None,
    }
}

fn is_call(value: &Value, function: &str) -> bool {
    matches!(
        value.as_array().map(Vec::as_slice),
        Some([Value::String(call), Value::String(name)]) if call == "call" && name == function
    )
}

/// The body lines of the verify recipe whose step id is `id`.
#[cfg(test)]
pub(crate) fn recipe_lines(id: &str) -> Vec<String> {
    let dump = read(&crate::workspace_root().unwrap()).unwrap();
    let module = dump.verify_module().unwrap();
    let (name, recipe) = module
        .recipes
        .iter()
        .find(|(name, recipe)| {
            attributes(name, recipe)
                .unwrap()
                .metadata
                .get("id")
                .map(String::as_str)
                == Some(id)
        })
        .unwrap_or_else(|| panic!("no verify recipe has id `{id}`"));
    recipe
        .lines(name)
        .unwrap()
        .into_iter()
        .map(str::to_owned)
        .collect()
}
