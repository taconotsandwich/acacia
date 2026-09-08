use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
    process::Command,
};

use acacia_engine_packages::managed_sources::{ManagedProfileCase, ManagedProjectSources};
use serde::Deserialize;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub(super) struct Evaluation {
    pub properties: BTreeMap<String, String>,
    pub items: Items,
}

#[derive(Debug, Deserialize)]
pub(super) struct Items {
    #[serde(rename = "Compile")]
    pub compile: Vec<CompileItem>,
}

#[derive(Debug, Deserialize)]
pub(super) struct CompileItem {
    #[serde(rename = "Identity")]
    pub identity: String,
}

pub(super) fn properties(root: &Path, case: &ManagedProfileCase, directory: &Path) -> Vec<String> {
    vec![
        format!(
            "-p:AcaciaEnginePackageDefines={}",
            case.defines.replace(';', "%3B")
        ),
        format!("-p:AcaciaEditor={}", case.editor),
        format!(
            "-p:ArtifactsPath={}",
            root.join(directory).join("artifacts").display()
        ),
        "-p:Configuration=Debug".into(),
        "-p:UseSharedCompilation=false".into(),
    ]
}

pub(super) fn evaluate(
    root: &Path,
    project: &ManagedProjectSources,
    case: &ManagedProfileCase,
    directory: &Path,
    log: &Path,
) -> Result<Evaluation, String> {
    let bytes = super::logged(
        Command::new("dotnet")
            .current_dir(root)
            .args([
                "msbuild",
                &project.project,
                "-nologo",
                "-getItem:Compile",
                "-getProperty:DefineConstants,TargetPath,EnableDefaultCompileItems",
            ])
            .args(properties(root, case, directory)),
        log,
    )?;
    serde_json::from_slice(&bytes).map_err(|error| {
        format!(
            "{}: invalid MSBuild evaluation: {error}; log: {}",
            project.project,
            log.display()
        )
    })
}

pub(super) fn source_mismatches(
    project: &ManagedProjectSources,
    expected: &BTreeSet<String>,
    evaluation: &Evaluation,
) -> Vec<String> {
    let mut failures = Vec::new();
    let mut actual = BTreeSet::new();
    for item in &evaluation.items.compile {
        let path = item.identity.replace('\\', "/");
        if !actual.insert(path.clone()) {
            failures.push(format!(
                "{}: repeated compile input {path}",
                project.project
            ));
        }
    }
    if evaluation
        .properties
        .get("EnableDefaultCompileItems")
        .map(String::as_str)
        != Some("false")
    {
        failures.push(format!(
            "{}: managed compile inputs must come from the source catalog",
            project.project
        ));
    }
    for file in actual.difference(expected) {
        let requirements = project
            .groups
            .iter()
            .find(|group| group.files.contains(file))
            .map(|group| format!("{:?}", group.requirements))
            .unwrap_or_else(|| "unowned source".into());
        failures.push(format!(
            "{}: unexpected compile input {file}; requires {requirements}",
            project.project
        ));
    }
    for file in expected.difference(&actual) {
        failures.push(format!(
            "{}: missing required compile input {file}",
            project.project
        ));
    }
    failures
}
