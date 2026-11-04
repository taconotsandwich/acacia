//! The C# half of the site: the public types of `Acacia.Engine`, in the player
//! configuration shipped games compile against, so no page promises a type a
//! shipped build lacks.

use std::{path::Path, process::Command};

use serde::Deserialize;

use super::{read_text, run, Content, Entry, Language};

const PROJECT: &str = "dotnet/Acacia/Engine/Acacia.Engine.csproj";

/// Public only because the source generator and the native layer reach them.
/// A name missing here costs one extra page.
const INTERNAL_TYPES: &[&str] = &[
    "DataRegistration",
    "FfiTypes",
    "LayoutAssertions",
    "LayoutHashes",
    "NativeMethods",
    "ScriptFactory",
    "ScriptRegistration",
    "StatusCode",
];

/// The one `Ffi` type scripts use.
const PUBLIC_FFI_TYPE: &str = "FfiRenderMode";

/// One row of `Acacia.Weaver --api-inventory`.
#[derive(Deserialize)]
struct ApiType {
    namespace: String,
    name: String,
    display: String,
    kind: String,
}

pub(super) fn entries(root: &Path, work: &Path) -> Result<Vec<Entry>, String> {
    // Its own artifacts folder, so this configuration does not overwrite the
    // editor one the verifier builds.
    let artifacts = work.join("managed");
    run(
        Command::new("dotnet")
            .current_dir(root)
            .args(["build", PROJECT, "--nologo", "-v", "quiet"])
            .args(["-p:AcaciaEditor=false", "--artifacts-path"])
            .arg(&artifacts)
            .env("DOTNET_CLI_USE_MSBUILD_SERVER", "0")
            .env("MSBUILDDISABLENODEREUSE", "1")
            .env("UseSharedCompilation", "false"),
        "dotnet build",
    )?;
    let inventory = work.join("csharp-api.json");
    let output = artifacts.join("bin");
    run(
        Command::new("dotnet")
            .arg(output.join("Acacia.Weaver/debug/Acacia.Weaver.dll"))
            .args(["--api-inventory", "--assembly"])
            .arg(output.join("Acacia.Engine/debug/Acacia.Engine.dll"))
            .arg("--output")
            .arg(&inventory),
        "Acacia.Weaver --api-inventory",
    )?;
    let types: Vec<ApiType> = serde_json::from_str(&read_text(&inventory)?)
        .map_err(|error| format!("parse {}: {error}", inventory.display()))?;
    Ok(types
        .into_iter()
        .filter(|api| !is_internal(&api.name))
        .map(entry)
        .collect())
}

/// `name` is a metadata name such as `Outer`1.Inner`. A type nested in an
/// internal one is internal too.
fn is_internal(name: &str) -> bool {
    name.split('.').any(|part| {
        let part = part.split('`').next().unwrap_or(part);
        INTERNAL_TYPES.contains(&part) || (part.starts_with("Ffi") && part != PUBLIC_FFI_TYPE)
    })
}

fn entry(api: ApiType) -> Entry {
    let (group, path) = if api.namespace.is_empty() {
        ("global".to_string(), api.display.clone())
    } else {
        let path = format!("{}.{}", api.namespace, api.display);
        (api.namespace, path)
    };
    // A backtick would end the link in `SUMMARY.md`, and the arity keeps
    // `Foo` and `Foo<T>` apart.
    let page = format!(
        "api/{}/{group}/{}.md",
        Language::CSharp.folder(),
        api.name.replace('`', "-")
    );
    Entry {
        language: Language::CSharp,
        group,
        name: api.display,
        kind: api.kind,
        path,
        page,
        content: Content::default(),
    }
}

#[cfg(test)]
#[path = "../tests/docs/csharp/mod.rs"]
mod tests;
