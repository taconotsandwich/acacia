//! The C# half of the site: the public types of `Acacia.Engine`, in the player
//! configuration shipped games compile against, so no page promises a type a
//! shipped build lacks. DocFX reads the woven assembly and its XML docs into YAML
//! with every type and member. Only that YAML is used: DocFX's own site could
//! not hold the Rust half.

mod members;
mod model;

use std::{
    env::consts::EXE_EXTENSION,
    fs,
    path::{Path, PathBuf},
    process::Command,
};

use self::model::TypeFile;
use super::{read_text, run, Entry};
use acacia_dev_support::dev_tools::PINS;

const PROJECT: &str = "dotnet/Acacia/Engine/Acacia.Engine.csproj";

const ASSEMBLY: &str = "Acacia.Engine";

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
    let docfx = docfx_tool(root, work)?;
    // Cleared every run: the YAML of a removed type would keep its page alive.
    let folder = work.join("csharp");
    if folder.exists() {
        fs::remove_dir_all(&folder)
            .map_err(|error| format!("clear {}: {error}", folder.display()))?;
    }
    let built = artifacts.join("bin").join(ASSEMBLY).join("debug");
    copy_input(&built, &folder.join("input"))?;
    write_text(&folder.join("docfx.json"), &docfx_config().to_string())?;
    run(
        Command::new(docfx)
            .current_dir(&folder)
            .args(["metadata", "docfx.json"]),
        "docfx metadata",
    )?;
    Ok(members::entries(read_type_files(&folder.join("api"))?))
}

/// Under the target folder and per pin, rather than in `.config/dotnet-tools.json`:
/// `dotnet tool restore` runs in the fast verify path, and every verifier would
/// download it.
fn docfx_tool(root: &Path, work: &Path) -> Result<PathBuf, String> {
    let folder = work.join("tools").join(format!("docfx-{}", PINS.docfx));
    let tool = folder.join("docfx").with_extension(EXE_EXTENSION);
    if !tool.is_file() {
        run(
            Command::new("dotnet")
                .current_dir(root)
                .args(["tool", "install", "docfx", "--version", &PINS.docfx])
                .arg("--tool-path")
                .arg(&folder),
            "dotnet tool install docfx",
        )?;
    }
    Ok(tool)
}

fn docfx_config() -> serde_json::Value {
    serde_json::json!({
        "metadata": [{
            "src": [{ "src": "input", "files": [format!("{ASSEMBLY}.dll")] }],
            "dest": "api",
            "memberLayout": "samePage",
            "namespaceLayout": "flattened",
        }],
    })
}

/// The assembly, what it references, and its XML docs made to fit it.
fn copy_input(built: &Path, input: &Path) -> Result<(), String> {
    let describe = |error| format!("copy from {}: {error}", built.display());
    fs::create_dir_all(input).map_err(|error| format!("create {}: {error}", input.display()))?;
    for file in fs::read_dir(built).map_err(describe)? {
        let path = file.map_err(describe)?.path();
        if let Some(name) = path.file_name().filter(|_| has_extension(&path, "dll")) {
            fs::copy(&path, input.join(name)).map_err(describe)?;
        }
    }
    let xml = format!("{ASSEMBLY}.xml");
    write_text(
        &input.join(&xml),
        &with_woven_fields(&read_text(&built.join(&xml))?),
    )
}

/// The Weaver turns a script's public fields into properties after the compiler
/// has written the XML, so their docs name fields that no longer exist. Each
/// field's docs are repeated under the property's name, and DocFX ignores
/// whichever of the two names no member has.
fn with_woven_fields(xml: &str) -> String {
    const FIELD: &str = "<member name=\"F:";
    const CLOSE: &str = "</member>";
    let mut patched = String::with_capacity(xml.len());
    let mut rest = xml;
    while let Some(start) = rest.find(FIELD) {
        let Some(length) = rest[start..].find(CLOSE) else {
            break;
        };
        let end = start + length + CLOSE.len();
        patched.push_str(&rest[..end]);
        patched.push('\n');
        patched.push_str(&rest[start..end].replacen("name=\"F:", "name=\"P:", 1));
        rest = &rest[end..];
    }
    patched.push_str(rest);
    patched
}

fn read_type_files(api: &Path) -> Result<Vec<TypeFile>, String> {
    let describe = |error| format!("read {}: {error}", api.display());
    let mut files = Vec::new();
    for file in fs::read_dir(api).map_err(describe)? {
        let path = file.map_err(describe)?.path();
        if has_extension(&path, "yml") && !path.ends_with("toc.yml") {
            let file = serde_saphyr::from_str(&read_text(&path)?)
                .map_err(|error| format!("read {}: {error}", path.display()))?;
            files.push(file);
        }
    }
    Ok(files)
}

fn has_extension(path: &Path, extension: &str) -> bool {
    path.extension().is_some_and(|found| found == extension)
}

fn write_text(path: &Path, text: &str) -> Result<(), String> {
    fs::write(path, text).map_err(|error| format!("write {}: {error}", path.display()))
}

#[cfg(test)]
#[path = "../tests/docs/csharp/mod.rs"]
mod tests;
