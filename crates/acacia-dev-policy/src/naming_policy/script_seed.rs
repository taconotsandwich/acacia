//! Seed report generator for the lane that authors per-crate `pub mod script`
//! modules.
//!
//! Runs `TwinCheckAnalyzer` in seed mode (`AcaciaEmitTwinSeed=true`) against
//! the full public Rust API across engine/editor/testing crates and collects
//! every matched `(crate, target_assembly, rust_kind, rust_name, cs_twin)` row.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;
use std::process::Command;

use super::rust_public_api;

/// One matched Rust item and its C# twin, emitted by `TwinCheckAnalyzer` via
/// `ACAAPI009` when `AcaciaEmitTwinSeed=true`.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct SeedRow {
    pub crate_name: String,
    pub target_assembly: String,
    pub rust_kind: String,
    pub rust_name: String,
    pub cs_twin: String,
}

impl SeedRow {
    pub fn to_tsv_line(&self) -> String {
        format!(
            "{}\t{}\t{}\t{}\t{}",
            self.crate_name, self.target_assembly, self.rust_kind, self.rust_name, self.cs_twin
        )
    }
}

/// Candidate workspace library crates scanned by default when `script-seed`
/// generates a full-public Rust API snapshot without `--rust-api`.
pub const DEFAULT_SEED_CRATES: &[&str] = &[
    "acacia-script-rs",
    "acacia-core",
    "acacia-value",
    "acacia-curve",
    "acacia-ecs",
    "acacia-app",
    "acacia-asset",
    "acacia-loader",
    "acacia-node",
    "acacia-spline",
    "acacia-tree",
    "acacia-zone",
    "acacia-profiler",
    "acacia-input",
    "acacia-window",
    "acacia-gizmos",
    "acacia-gpu",
    "acacia-image",
    "acacia-shader",
    "acacia-render",
    "acacia-render2d",
    "acacia-render3d",
    "acacia-light2d",
    "acacia-light3d",
    "acacia-line",
    "acacia-material",
    "acacia-mesh",
    "acacia-post",
    "acacia-environment",
    "acacia-water",
    "acacia-cloth",
    "acacia-animation2d",
    "acacia-animation3d",
    "acacia-audio-core",
    "acacia-audio-device",
    "acacia-audio-effects",
    "acacia-audio-event",
    "acacia-audio-event-model",
    "acacia-audio-mixer",
    "acacia-audio-mixer-control",
    "acacia-audio-spatial",
    "acacia-audio-voice",
    "acacia-audio-midi",
    "acacia-audio-bank",
    "acacia-audio-analysis",
    "acacia-audio-clock",
    "acacia-audio-source-graph",
    "acacia-behavior",
    "acacia-collections",
    "acacia-http-server",
    "acacia-navigation",
    "acacia-navigation2d",
    "acacia-navigation3d",
    "acacia-net",
    "acacia-vfx",
    "acacia-particles2d",
    "acacia-particles3d",
    "acacia-physics2d",
    "acacia-physics3d",
    "acacia-storage",
    "acacia-terrain",
    "acacia-terrain2d",
    "acacia-tilemap-core",
    "acacia-tilemap",
    "acacia-tilemap3d",
    "acacia-tween",
    "acacia-ui-api",
    "acacia-ui-core",
    "acacia-ui-mount",
    "acacia-ui-style",
    "acacia-ui-input",
    "acacia-video",
    "acacia-test",
];

const SEED_PROJECTS: &[&str] = &[
    "dotnet/Acacia/Engine/Acacia.Engine.csproj",
    "dotnet/Acacia/Editor/Acacia.Editor.csproj",
    "dotnet/Acacia/Testing/Acacia.Testing.csproj",
];

/// Generate the seed list of matched Rust items and their C# twins.
///
/// When `rust_api_override` is `Some`, reads that TSV (promoting every data row
/// to `script`) instead of re-running `cargo-public-api` across all candidate
/// crates.
pub fn collect_script_seed(root: &Path, rust_api_override: Option<&Path>) -> Result<Vec<SeedRow>, String> {
    let seed_dir = root.join("target/acacia-dev/script-seed");
    fs::create_dir_all(&seed_dir).map_err(|error| format!("create {}: {error}", seed_dir.display()))?;
    let seed_tsv_path = seed_dir.join("rust-public-api.tsv");

    let tsv_text = match rust_api_override {
        Some(path) => {
            let raw = fs::read_to_string(path).map_err(|error| format!("read {}: {error}", path.display()))?;
            promote_all_rows_to_script(&raw)
        }
        None => rust_public_api::generate_all_public_seed_tsv(root, DEFAULT_SEED_CRATES)?,
    };
    fs::write(&seed_tsv_path, &tsv_text).map_err(|error| format!("write {}: {error}", seed_tsv_path.display()))?;

    let out_root = root.join("target/acacia-dev/dotnet-lint");
    run_dotnet(
        root,
        &[
            "build",
            "dotnet/Acacia/Analyzers/Acacia.Analyzers.csproj",
            "-nologo",
            "-v:minimal",
        ],
    )?;

    let out_root_arg = format!("-p:AcaciaDotnetOutputRoot={}", out_root.display());
    let tsv_arg = format!("-p:AcaciaRustPublicApiTsv={}", seed_tsv_path.display());

    // Build source generator / dependencies into the lint output root first if
    // missing so `--no-dependencies` on Engine/Editor/Testing succeeds cleanly.
    for dep in [
        "dotnet/Acacia/SourceGenerator/Acacia.SourceGenerator.csproj",
        "dotnet/Acacia/Weaver/Acacia.Weaver.csproj",
    ] {
        run_dotnet(root, &["build", dep, "-nologo", "-v:quiet", &out_root_arg])?;
    }

    let mut rows = BTreeSet::new();
    for project in SEED_PROJECTS {
        run_dotnet(
            root,
            &[
                "restore",
                project,
                "-nologo",
                "-v:quiet",
                "-p:AcaciaEditor=true",
                &out_root_arg,
            ],
        )?;
        let output = run_dotnet(
            root,
            &[
                "build",
                project,
                "--no-incremental",
                "--no-dependencies",
                "--no-restore",
                "-nologo",
                "-v:minimal",
                "-p:AcaciaEditor=true",
                "-p:AcaciaEmitTwinSeed=true",
                &tsv_arg,
                &out_root_arg,
            ],
        )?;
        for row in parse_seed_diagnostics(&output) {
            rows.insert(row);
        }
    }

    Ok(rows.into_iter().collect())
}

/// Render sorted seed rows to deterministic TSV text.
pub fn render_seed_tsv(rows: &[SeedRow]) -> String {
    let mut out = String::new();
    out.push_str("# Generated by `naming-policy script-seed`\n");
    out.push_str("# Columns: crate\ttarget_assembly\trust_kind\trust_name\tcs_twin\n");
    for row in rows {
        out.push_str(&row.to_tsv_line());
        out.push('\n');
    }
    out
}

/// Count seed rows per crate, sorted by descending count then crate name.
pub fn counts_by_crate(rows: &[SeedRow]) -> Vec<(String, usize)> {
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for row in rows {
        *counts.entry(row.crate_name.clone()).or_default() += 1;
    }
    let mut pairs: Vec<(String, usize)> = counts.into_iter().collect();
    pairs.sort_by(|left, right| right.1.cmp(&left.1).then_with(|| left.0.cmp(&right.0)));
    pairs
}

/// Parse `ACAAPI009` diagnostic lines emitted by `dotnet build` with
/// `AcaciaEmitTwinSeed=true`.
pub fn parse_seed_diagnostics(output: &str) -> Vec<SeedRow> {
    let mut rows = BTreeSet::new();
    let marker = "warning ACAAPI009: ";
    for line in output.lines() {
        let Some(pos) = line.find(marker) else {
            continue;
        };
        let rest = &line[pos + marker.len()..];
        let payload = match rest.rfind(" [") {
            Some(idx) if rest.ends_with(']') => &rest[..idx],
            _ => rest,
        };
        let parts: Vec<&str> = payload.split('\t').collect();
        if parts.len() == 5 {
            rows.insert(SeedRow {
                crate_name: parts[0].trim().to_owned(),
                target_assembly: parts[1].trim().to_owned(),
                rust_kind: parts[2].trim().to_owned(),
                rust_name: parts[3].trim().to_owned(),
                cs_twin: parts[4].trim().to_owned(),
            });
        }
    }
    rows.into_iter().collect()
}

fn promote_all_rows_to_script(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len() + raw.lines().count() * 8);
    for line in raw.lines() {
        if line.is_empty() || line.starts_with('#') {
            out.push_str(line);
            out.push('\n');
            continue;
        }
        let cols: Vec<&str> = line.split('\t').collect();
        if cols.len() >= 7 {
            out.push_str(&cols[..6].join("\t"));
            out.push_str("\tscript\n");
        } else if cols.len() == 6 {
            out.push_str(line);
            out.push_str("\tscript\n");
        }
    }
    out
}

fn run_dotnet(root: &Path, args: &[&str]) -> Result<String, String> {
    let output = Command::new("dotnet")
        .current_dir(root)
        .args(args)
        .output()
        .map_err(|error| format!("run `dotnet {}`: {error}", args.join(" ")))?;
    let combined = format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    if !output.status.success() {
        return Err(format!(
            "`dotnet {}` failed ({}):\n{combined}",
            args.join(" "),
            output.status
        ));
    }
    Ok(combined)
}
