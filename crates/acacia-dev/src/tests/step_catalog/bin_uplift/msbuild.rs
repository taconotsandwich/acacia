//! What a `dotnet build` or `dotnet test` of a project runs and names: the
//! `Exec` tasks that start Cargo in the project and every project it
//! references, and the values of their properties, with `$(Property)` read
//! from the command's `-p:` options, then from the projects' unconditional
//! or defaulting definitions in file order.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

#[derive(Debug, Default)]
pub(super) struct Project {
    /// The command lines of every `Exec` that starts Cargo, one word per
    /// entry.
    pub(super) commands: Vec<Vec<String>>,
    /// Every property's value, such as a path its tests read.
    pub(super) values: Vec<String>,
}

/// What `dotnet <words>` builds.
pub(super) fn project(root: &Path, words: &[String]) -> Result<Project, String> {
    let mut properties = BTreeMap::new();
    let mut project = None;
    for word in words {
        if let Some(assignment) = word
            .strip_prefix("-p:")
            .or_else(|| word.strip_prefix("/p:"))
        {
            if let Some((name, value)) = assignment.split_once('=') {
                properties.insert(name.to_owned(), value.to_owned());
            }
        } else if word.ends_with("proj") && project.is_none() {
            project = Some(word.clone());
        }
    }
    let mut found = Project::default();
    let Some(project) = project else {
        return Ok(found);
    };
    let mut seen = BTreeSet::new();
    visit(
        root,
        &normalize(&project),
        &properties,
        &mut seen,
        &mut found,
    )?;
    Ok(found)
}

fn visit(
    root: &Path,
    project: &str,
    given: &BTreeMap<String, String>,
    seen: &mut BTreeSet<String>,
    found: &mut Project,
) -> Result<(), String> {
    if !seen.insert(project.to_owned()) {
        return Ok(());
    }
    let text = std::fs::read_to_string(root.join(project))
        .map_err(|error| format!("read {project}: {error}"))?;
    let document =
        roxmltree::Document::parse(&text).map_err(|error| format!("parse {project}: {error}"))?;
    let folder = project.rsplit_once('/').map_or("", |(folder, _)| folder);
    let mut properties = given.clone();
    properties.insert("MSBuildThisFileDirectory".to_owned(), format!("{folder}/"));
    properties.insert("MSBuildProjectDirectory".to_owned(), folder.to_owned());
    for node in document.descendants().filter(roxmltree::Node::is_element) {
        let parent = node.parent().map(|parent| parent.tag_name().name());
        if parent == Some("PropertyGroup") {
            let name = node.tag_name().name().to_owned();
            if given.contains_key(&name) {
                continue;
            }
            let defaulting = node
                .attribute("Condition")
                .is_some_and(|condition| condition.replace(' ', "") == format!("'$({name})'==''"));
            if node.attribute("Condition").is_none() || defaulting {
                if defaulting && properties.contains_key(&name) {
                    continue;
                }
                let value = expand(node.text().unwrap_or_default(), &properties);
                found.values.push(value.clone());
                properties.insert(name, value);
            }
        } else if node.tag_name().name() == "Exec" {
            let command = expand(node.attribute("Command").unwrap_or_default(), &properties);
            let words = command
                .split_whitespace()
                .map(|word| word.trim_matches('"').to_owned())
                .collect::<Vec<_>>();
            if words.first().map(String::as_str) == Some("cargo") {
                found.commands.push(words);
            }
        } else if node.tag_name().name() == "ProjectReference" {
            if let Some(include) = node.attribute("Include") {
                let referenced = normalize(&format!("{folder}/{}", include.replace('\\', "/")));
                visit(root, &referenced, given, seen, found)?;
            }
        }
    }
    Ok(())
}

/// `$(Name)` replaced by its value, and a path function over the project's
/// folder by that path relative to the workspace root.
fn expand(text: &str, properties: &BTreeMap<String, String>) -> String {
    let mut text = text.trim().to_owned();
    for (prefix, suffix) in [
        ("$([System.IO.Path]::GetFullPath('", "'))"),
        ("$([MSBuild]::NormalizePath('", "'))"),
    ] {
        if let Some(inner) = text
            .strip_prefix(prefix)
            .and_then(|rest| rest.strip_suffix(suffix))
        {
            text = normalize(&expand(inner, properties));
        }
    }
    let mut out = String::new();
    let mut rest = text.as_str();
    while let Some(at) = rest.find("$(") {
        out.push_str(&rest[..at]);
        let after = &rest[at + 2..];
        let end = after.find(')').unwrap_or(after.len());
        let name = &after[..end];
        match properties.get(name) {
            Some(value) => out.push_str(value),
            None => {
                out.push_str("<$");
                out.push_str(name);
                out.push('>');
            }
        }
        rest = after.get(end + 1..).unwrap_or_default();
    }
    out.push_str(rest);
    out
}

/// A path relative to the workspace root, with `.` and `..` resolved; the
/// root itself is `.`.
fn normalize(path: &str) -> String {
    let mut parts: Vec<&str> = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            _ => parts.push(part),
        }
    }
    if parts.is_empty() {
        ".".to_owned()
    } else {
        parts.join("/")
    }
}
