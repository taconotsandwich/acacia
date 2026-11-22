//! What a `just` command line runs: each recipe it names, after the
//! recipes that recipe depends on, read from the justfile's dump. Every
//! recipe takes its arguments as positional parameters, as the justfile
//! sets.

use std::collections::BTreeMap;

use super::shell::{self, Command};
use crate::step_catalog::dump::Dump;

/// How deep recipes may call recipes: deeper is a cycle.
const DEPTH: usize = 8;

/// The commands `just <words>` runs under `env`.
pub(super) fn commands(
    dump: &Dump,
    words: &[String],
    env: &BTreeMap<String, Option<String>>,
) -> Result<Vec<Command>, String> {
    run(dump, words, env, 0)
}

/// Only exact catalog introspection actions run no recipes or child commands.
pub(super) fn read_only_dump(words: &[String]) -> bool {
    match recipe_words(words) {
        [action] => action == "--dump",
        [action, format, value] => {
            action == "--dump" && format == "--dump-format" && value == "json"
        }
        _ => false,
    }
}

fn recipe_words(mut words: &[String]) -> &[String] {
    while let Some(first) = words.first() {
        match first.as_str() {
            "--justfile" | "-f" => words = words.get(2..).unwrap_or_default(),
            "--quiet" | "-q" => words = &words[1..],
            _ => break,
        }
    }
    words
}

fn run(
    dump: &Dump,
    words: &[String],
    env: &BTreeMap<String, Option<String>>,
    depth: usize,
) -> Result<Vec<Command>, String> {
    if depth > DEPTH {
        return Err(format!(
            "`just {}` calls recipes {DEPTH} deep",
            words.join(" ")
        ));
    }
    let mut words = recipe_words(words);
    if read_only_dump(words) {
        return Ok(Vec::new());
    }
    let mut found = Vec::new();
    while let Some((name, rest)) = words.split_first() {
        let recipe = dump
            .recipe(name)
            .ok_or_else(|| format!("`just {name}`: the justfile has no such recipe"))?;
        let (parameters, variadic) = recipe.parameters();
        let taken = if variadic {
            rest.len()
        } else {
            parameters.len().min(rest.len())
        };
        let mut args = rest[..taken].to_vec();
        args.resize(parameters.len().max(args.len()), String::new());
        words = &rest[taken..];
        // Those after `&&` run after the body, but in the same step.
        // The dump writes a literal argument as a string and any expression
        // as an array, so only literals are known before just runs.
        for dependency in &recipe.dependencies {
            let mut call = vec![dependency.recipe.clone()];
            for argument in &dependency.arguments {
                let serde_json::Value::String(word) = argument else {
                    return Err(format!(
                        "`just {name}`: dependency `{}` takes a computed argument",
                        dependency.recipe
                    ));
                };
                call.push(word.clone());
            }
            found.extend(run(dump, &call, env, depth + 1)?);
        }
        let mut env = env.clone();
        for (key, value) in recipe.env() {
            env.insert(key, Some(value));
        }
        let values = parameters
            .iter()
            .cloned()
            .zip(args.iter().cloned())
            .collect::<BTreeMap<_, _>>();
        let lines = recipe.text(&values);
        let scripts = if recipe.shebang() {
            vec![lines.join("\n")]
        } else {
            linewise(&lines)
        };
        for text in scripts {
            for command in shell::commands(&text, &args, &env)? {
                if command.words.first().map(String::as_str) == Some("just") {
                    found.extend(run(dump, &command.words[1..], &command.env, depth + 1)?);
                } else {
                    found.push(command);
                }
            }
        }
    }
    Ok(found)
}

/// A linewise recipe's body as the scripts just runs, each in a shell of its
/// own: every line with those a `\` continues it into, without the `@` or
/// `-` that only changes how just runs it.
pub(super) fn linewise(lines: &[String]) -> Vec<String> {
    let mut scripts = Vec::new();
    let mut text = String::new();
    for line in lines {
        let line = if text.is_empty() {
            line.trim_start().trim_start_matches(['@', '-'])
        } else {
            line.as_str()
        };
        text.push_str(line);
        text.push('\n');
        if !line.ends_with('\\') {
            scripts.push(std::mem::take(&mut text));
        }
    }
    if !text.is_empty() {
        scripts.push(text);
    }
    scripts
}
