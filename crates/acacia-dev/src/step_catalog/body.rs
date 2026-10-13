//! A step recipe's body: an optional line that removes the step's outputs,
//! the one tool line, and an optional line that checks what the tool wrote.

pub(super) struct Body {
    /// Every line, one word per entry.
    pub(super) lines: Vec<Vec<String>>,
    /// The names `env -u` removes from the tool's environment.
    pub(super) unset: Vec<String>,
    pub(super) command: Vec<String>,
}

/// The lines that check what the tool wrote: each starts with one of these.
const CHECKS: &[&[&str]] = &[
    &[
        "cargo",
        "run",
        "--quiet",
        "-p",
        "acacia-acceptance",
        "--",
        "partition",
    ],
    &[".config/just/require-produced"],
];
const FEATURE_CHECK: &[&str] = &["cargo", "run", "-p", "acacia-dev", "--", "feature-check"];

pub(super) fn split(what: &str, lines: &[&str]) -> Result<Body, String> {
    if lines.is_empty() || lines.len() > 3 {
        return Err(format!("{what}: a step body has one to three lines"));
    }
    let all = lines
        .iter()
        .map(|line| words(what, line))
        .collect::<Result<Vec<_>, _>>()?;
    let mut lines = all.clone();
    if lines.len() > 1 && has_prefix(&lines[0], &["rm", "-f"]) {
        lines.remove(0);
    }
    if lines.len() > 1 && lines.last().is_some_and(|line| is_check(line)) {
        lines.pop();
    }
    let [tool] = lines.as_slice() else {
        return Err(format!(
            "{what}: a step body is at most an `rm -f` of its outputs, one tool line, and a check line"
        ));
    };
    let mut tool = tool.as_slice();
    let mut unset = Vec::new();
    if tool.first().is_some_and(|word| word == "env") {
        tool = &tool[1..];
        while let [flag, name, rest @ ..] = tool {
            if flag != "-u" {
                break;
            }
            unset.push(name.clone());
            tool = rest;
        }
    }
    match tool.first() {
        None => Err(format!("{what}: a step line runs a program")),
        Some(program) if program.starts_with('-') || program.contains('=') => Err(format!(
            "{what}: `{program}`: a step sets its environment with env attributes and only unsets names with `env -u`"
        )),
        Some(_) => Ok(Body {
            lines: all,
            unset,
            command: unwrap_feature_check(tool).to_vec(),
        }),
    }
}

fn is_check(line: &[String]) -> bool {
    CHECKS.iter().any(|check| has_prefix(line, check))
}

/// The command a `feature-check` wrapper runs in its disposable copy.
pub(super) fn unwrap_feature_check<T: AsRef<str>>(command: &[T]) -> &[T] {
    if command.len() > FEATURE_CHECK.len() && has_prefix(command, FEATURE_CHECK) {
        &command[FEATURE_CHECK.len()..]
    } else {
        command
    }
}

fn has_prefix<T: AsRef<str>>(words: &[T], prefix: &[&str]) -> bool {
    words.len() >= prefix.len()
        && words
            .iter()
            .zip(prefix)
            .all(|(word, expected)| word.as_ref() == *expected)
}

/// Splits a line as `sh` would, for the subset steps use: words of plain
/// characters and single-quoted text. Anything else the shell would
/// interpret is an error.
fn words(what: &str, line: &str) -> Result<Vec<String>, String> {
    let line = line.strip_prefix('@').unwrap_or(line);
    if line.starts_with('-') {
        return Err(format!("{what}: a step line may not ignore its failure"));
    }
    let mut words = Vec::new();
    let mut word: Option<String> = None;
    let mut quoted = false;
    for character in line.chars() {
        if quoted {
            if character == '\'' {
                quoted = false;
            } else {
                word.get_or_insert_with(String::new).push(character);
            }
        } else if character == '\'' {
            quoted = true;
            word.get_or_insert_with(String::new);
        } else if character == ' ' {
            words.extend(word.take());
        } else if character.is_ascii_alphanumeric() || "_./=:,+@%-".contains(character) {
            word.get_or_insert_with(String::new).push(character);
        } else {
            return Err(format!(
                "{what}: `{character}` outside single quotes is not supported in a step line"
            ));
        }
    }
    if quoted {
        return Err(format!("{what}: a single quote is not closed"));
    }
    words.extend(word);
    Ok(words)
}

#[cfg(test)]
#[path = "../tests/step_catalog/body/mod.rs"]
mod tests;
