use std::collections::{BTreeMap, BTreeSet};

use acacia_validation::CompletenessExclusion;

use acacia_dev_catalog::cargo_inventory::{CargoInventory, InventoryTarget};

#[cfg(test)]
use acacia_dev_catalog::cargo_inventory::{InventoryKind, InventoryPackage};

use super::{target_class, target_subject};

#[path = "exclusions/benchmarks.rs"]
mod benchmarks;
#[path = "exclusions/release_scope.rs"]
mod release_scope;

use benchmarks::BENCHMARK_EXCLUSIONS;
use release_scope::RELEASE_SCOPE_EXCLUSIONS;

#[derive(Clone, Copy)]
struct ExclusionRow {
    package: &'static str,
    target: &'static str,
    target_kind: &'static str,
    target_class: &'static str,
    rationale: &'static str,
}

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
struct ExclusionIdentity {
    package: String,
    target: String,
    target_kind: String,
    target_class: String,
}

const CUSTOM_BUILD_EXCLUSIONS: &[ExclusionRow] = &[
    ExclusionRow {
        package: "acacia-acl",
        target: "build-script-build",
        target_kind: "custom-build",
        target_class: "custom-build",
        rationale: "acacia-acl build script checks the vendored ACL and RTM sources and compiles the native bridge; it has no independent target selector and acacia-acl tests exercise its output.",
    },
    ExclusionRow {
        package: "acacia-animation2d",
        target: "build-script-build",
        target_kind: "custom-build",
        target_class: "custom-build",
        rationale: concat!(
            "acacia-animation2d build script is a Cargo implementation target with no ",
            "independent target selector; it is excluded from target-level test coverage.",
        ),
    },
    ExclusionRow {
        package: "acacia-animation2d-editor",
        target: "build-script-build",
        target_kind: "custom-build",
        target_class: "custom-build",
        rationale: concat!(
            "acacia-animation2d-editor build script compiles the 2D Skeleton Authoring ",
            "window HTML into embedded OUT_DIR assets when shell is enabled; it has no ",
            "independent Cargo target selector and only this implementation target is ",
            "excluded from target-level correctness mapping.",
        ),
    },
    ExclusionRow {
        package: "acacia-animation3d-editor",
        target: "build-script-build",
        target_kind: "custom-build",
        target_class: "custom-build",
        rationale: "acacia-animation3d-editor build script exports acacia_* native symbols from Linux test executables and has no independent Cargo target selector; only this implementation target is excluded from target-level correctness mapping.",
    },
    ExclusionRow {
        package: "acacia-audio-authoring-editor",
        target: "build-script-build",
        target_kind: "custom-build",
        target_class: "custom-build",
        rationale: "acacia-audio-authoring-editor build script compiles the event, music, game-sync and delivery panel HTML into embedded OUT_DIR assets when shell is enabled; it has no independent Cargo target selector and only this implementation target is excluded from target-level correctness mapping.",
    },
    ExclusionRow {
        package: "acacia-audio-ffi",
        target: "build-script-build",
        target_kind: "custom-build",
        target_class: "custom-build",
        rationale: concat!(
            "acacia-audio-ffi build script exports acacia_* native symbols from Linux ",
            "test, bench and example executables and has no independent Cargo target ",
            "selector; only this implementation target is excluded from target-level ",
            "correctness mapping.",
        ),
    },
    ExclusionRow {
        package: "acacia-audio-workspace-editor",
        target: "build-script-build",
        target_kind: "custom-build",
        target_class: "custom-build",
        rationale: "acacia-audio-workspace-editor build script compiles the audio hub HTML into embedded OUT_DIR assets when shell is enabled; it has no independent Cargo target selector and only this implementation target is excluded from target-level correctness mapping.",
    },
    ExclusionRow {
        package: "acacia-audio-media-editor",
        target: "build-script-build",
        target_kind: "custom-build",
        target_class: "custom-build",
        rationale: "acacia-audio-media-editor build script compiles the audio media and graph windows' HTML into embedded OUT_DIR assets when shell is enabled; it has no independent Cargo target selector and only this implementation target is excluded from target-level correctness mapping.",
    },
    ExclusionRow {
        package: "acacia-audio-mixer-editor",
        target: "build-script-build",
        target_kind: "custom-build",
        target_class: "custom-build",
        rationale: "acacia-audio-mixer-editor build script compiles the audio mixer's panel HTML into embedded OUT_DIR assets when shell is enabled; it has no independent Cargo target selector and only this implementation target is excluded from target-level correctness mapping.",
    },
    ExclusionRow {
        package: "acacia-audio-monitor-editor",
        target: "build-script-build",
        target_kind: "custom-build",
        target_class: "custom-build",
        rationale: "acacia-audio-monitor-editor build script compiles the live analysis, profiler, capture, voice-graph and remote window HTML into embedded OUT_DIR assets when shell is enabled; it has no independent Cargo target selector and only this implementation target is excluded from target-level correctness mapping.",
    },
    ExclusionRow {
        package: "acacia-audio-session-editor",
        target: "build-script-build",
        target_kind: "custom-build",
        target_class: "custom-build",
        rationale: "acacia-audio-session-editor build script compiles the audio document source panel into embedded OUT_DIR assets when shell is enabled; it has no independent Cargo target selector and only this implementation target is excluded from target-level correctness mapping.",
    },
    ExclusionRow {
        package: "acacia-audio-spatial-editor",
        target: "build-script-build",
        target_kind: "custom-build",
        target_class: "custom-build",
        rationale: "acacia-audio-spatial-editor build script compiles the spatial audio panel HTML and gizmo image into embedded OUT_DIR assets when shell is enabled; it has no independent Cargo target selector and only this implementation target is excluded from target-level correctness mapping.",
    },
    ExclusionRow {
        package: "acacia-behavior-editor",
        target: "build-script-build",
        target_kind: "custom-build",
        target_class: "custom-build",
        rationale: concat!(
            "acacia-behavior-editor build script compiles behavior graph editor assets into embedded ",
            "OUT_DIR assets when graph is enabled; it has no independent Cargo target selector and ",
            "only this implementation target is excluded from target-level correctness mapping.",
        ),
    },
    ExclusionRow {
        package: "acacia-behavior-ffi",
        target: "build-script-build",
        target_kind: "custom-build",
        target_class: "custom-build",
        rationale: concat!(
            "acacia-behavior-ffi build script exports acacia_* native symbols from Linux ",
            "test executables and has no independent Cargo target selector; only this ",
            "implementation target is excluded from target-level correctness mapping.",
        ),
    },
    ExclusionRow {
        package: "acacia-benchmark-support",
        target: "build-script-build",
        target_kind: "custom-build",
        target_class: "custom-build",
        rationale: "acacia-benchmark-support build script compiles the native Callgrind client-request bridge on Linux when the callgrind feature is on; it has no independent Cargo target selector and only this implementation target is excluded from target-level correctness mapping.",
    },
    ExclusionRow {
        package: "acacia-boot-linkcheck",
        target: "build-script-build",
        target_kind: "custom-build",
        target_class: "custom-build",
        rationale: "acacia-boot-linkcheck build script retains the external host ABI symbols in the bare linkcheck image under LTO; it has no independent Cargo target selector and the bare_link integration tests inspect that image's exported ABI.",
    },
    ExclusionRow {
        package: "acacia-build",
        target: "build-script-build",
        target_kind: "custom-build",
        target_class: "custom-build",
        rationale: "acacia-build build script reports the engine packages the build tool is compiled with, so it refuses a project that needs one it lacks; it has no independent Cargo target selector and is excluded from target-level test coverage.",
    },
    ExclusionRow {
        package: "acacia-cli",
        target: "build-script-build",
        target_kind: "custom-build",
        target_class: "custom-build",
        rationale: "acacia-cli build script is a Cargo implementation target with no independent target selector; it is excluded from target-level test coverage.",
    },
    ExclusionRow {
        package: "acacia-editor-app",
        target: "build-script-build",
        target_kind: "custom-build",
        target_class: "custom-build",
        rationale: "acacia-editor-app build script exports acacia_* native symbols from Linux test executables and has no independent Cargo target selector; only this implementation target is excluded from target-level correctness mapping.",
    },
    ExclusionRow {
        package: "acacia-editor-integration",
        target: "build-script-build",
        target_kind: "custom-build",
        target_class: "custom-build",
        rationale: concat!(
            "acacia-editor-integration build script exports acacia_* native symbols from Linux ",
            "test executables and has no independent Cargo target selector; only this ",
            "implementation target is excluded from target-level correctness mapping.",
        ),
    },
    ExclusionRow {
        package: "acacia-editor-runtime",
        target: "build-script-build",
        target_kind: "custom-build",
        target_class: "custom-build",
        rationale: "acacia-editor-runtime build script is a Cargo implementation target with no independent target selector; it is excluded from target-level test coverage.",
    },
    ExclusionRow {
        package: "acacia-editor-shaders",
        target: "build-script-build",
        target_kind: "custom-build",
        target_class: "custom-build",
        rationale: "acacia-editor-shaders build script is a Cargo implementation target with no independent target selector; it is excluded from target-level test coverage.",
    },
    ExclusionRow {
        package: "acacia-engine-identity",
        target: "build-script-build",
        target_kind: "custom-build",
        target_class: "custom-build",
        rationale: "acacia-engine-identity build script captures source or supplied engine provenance into compile-time environment values; it has no independent target selector and is excluded from target-level test coverage.",
    },
    ExclusionRow {
        package: "acacia-environment",
        target: "build-script-build",
        target_kind: "custom-build",
        target_class: "custom-build",
        rationale: concat!(
            "acacia-environment build script mirrors the workspace shaders tree into OUT_DIR as ",
            "minified WGSL that its sky and cloud shader registry embeds; it has no independent ",
            "Cargo target selector and only this implementation target is excluded from ",
            "target-level correctness mapping.",
        ),
    },
    ExclusionRow {
        package: "acacia-graph-editor",
        target: "build-script-build",
        target_kind: "custom-build",
        target_class: "custom-build",
        rationale: "acacia-graph-editor build script compiles acacia-graph editor-assets HTML and local CSS into embedded OUT_DIR assets and exports acacia_* native symbols from Linux test executables; it has no independent Cargo target selector and only this implementation target is excluded from target-level correctness mapping.",
    },
    ExclusionRow {
        package: "acacia-import",
        target: "build-script-build",
        target_kind: "custom-build",
        target_class: "custom-build",
        rationale: "acacia-import build script reports the engine packages the import worker is compiled with, so it refuses a project that needs one it lacks; it has no independent Cargo target selector and is excluded from target-level test coverage.",
    },
    ExclusionRow {
        package: "acacia-light2d",
        target: "build-script-build",
        target_kind: "custom-build",
        target_class: "custom-build",
        rationale: "acacia-light2d build script is a Cargo implementation target with no independent target selector; it is excluded from target-level test coverage.",
    },
    ExclusionRow {
        package: "acacia-light3d",
        target: "build-script-build",
        target_kind: "custom-build",
        target_class: "custom-build",
        rationale: "acacia-light3d build script is a Cargo implementation target with no independent target selector; it is excluded from target-level test coverage.",
    },
    ExclusionRow {
        package: "acacia-material",
        target: "build-script-build",
        target_kind: "custom-build",
        target_class: "custom-build",
        rationale: "acacia-material build script is a Cargo implementation target with no independent target selector; it is excluded from target-level test coverage.",
    },
    ExclusionRow {
        package: "acacia-net-editor",
        target: "build-script-build",
        target_kind: "custom-build",
        target_class: "custom-build",
        rationale: concat!(
            "acacia-net-editor build script compiles the Network window's HTML into ",
            "embedded OUT_DIR assets when shell is enabled; it has no independent Cargo ",
            "target selector and only this implementation target is excluded from ",
            "target-level correctness mapping.",
        ),
    },
    ExclusionRow {
        package: "acacia-net-ffi",
        target: "build-script-build",
        target_kind: "custom-build",
        target_class: "custom-build",
        rationale: concat!(
            "acacia-net-ffi build script exports acacia_* native symbols from Linux test ",
            "executables and has no independent Cargo target selector; only this ",
            "implementation target is excluded from target-level correctness mapping.",
        ),
    },
    ExclusionRow {
        package: "acacia-package-editor-fixture",
        target: "build-script-build",
        target_kind: "custom-build",
        target_class: "custom-build",
        rationale: "acacia-package-editor-fixture build script compiles fixture-package editor HTML and local CSS into embedded OUT_DIR assets; it has no independent Cargo target selector and only this implementation target is excluded from target-level correctness mapping.",
    },
    ExclusionRow {
        package: "acacia-physics3d-ffi",
        target: "build-script-build",
        target_kind: "custom-build",
        target_class: "custom-build",
        rationale: concat!(
            "acacia-physics3d-ffi build script exports acacia_* native symbols from Linux ",
            "test executables and has no independent Cargo target selector; only this ",
            "implementation target is excluded from target-level correctness mapping.",
        ),
    },
    ExclusionRow {
        package: "acacia-play-child",
        target: "build-script-build",
        target_kind: "custom-build",
        target_class: "custom-build",
        rationale: "acacia-play-child build script is a Cargo implementation target with no independent target selector; it is excluded from target-level test coverage.",
    },
    ExclusionRow {
        package: "acacia-post",
        target: "build-script-build",
        target_kind: "custom-build",
        target_class: "custom-build",
        rationale: "acacia-post build script is a Cargo implementation target with no independent target selector; it is excluded from target-level test coverage.",
    },
    ExclusionRow {
        package: "acacia-project",
        target: "build-script-build",
        target_kind: "custom-build",
        target_class: "custom-build",
        rationale: "acacia-project build script captures the Cargo target triple into a compile-time environment value; it has no independent target selector and is excluded from target-level test coverage.",
    },
    ExclusionRow {
        package: "acacia-render",
        target: "build-script-build",
        target_kind: "custom-build",
        target_class: "custom-build",
        rationale: "acacia-render build script is a Cargo implementation target with no independent target selector; it is excluded from target-level test coverage.",
    },
    ExclusionRow {
        package: "acacia-render2d",
        target: "build-script-build",
        target_kind: "custom-build",
        target_class: "custom-build",
        rationale: "acacia-render2d build script is a Cargo implementation target with no independent target selector; it is excluded from target-level test coverage.",
    },
    ExclusionRow {
        package: "acacia-render3d",
        target: "build-script-build",
        target_kind: "custom-build",
        target_class: "custom-build",
        rationale: "acacia-render3d build script is a Cargo implementation target with no independent target selector; it is excluded from target-level test coverage.",
    },
    ExclusionRow {
        package: "acacia-runtime",
        target: "build-script-build",
        target_kind: "custom-build",
        target_class: "custom-build",
        rationale: "acacia-runtime build script is a Cargo implementation target with no independent target selector; it is excluded from target-level test coverage.",
    },
    ExclusionRow {
        package: "acacia-runtime-cdylib",
        target: "build-script-build",
        target_kind: "custom-build",
        target_class: "custom-build",
        rationale: "acacia-runtime-cdylib build script is a Cargo implementation target with no independent target selector; it is excluded from target-level test coverage.",
    },
    ExclusionRow {
        package: "acacia-script-cs",
        target: "build-script-build",
        target_kind: "custom-build",
        target_class: "custom-build",
        rationale: "acacia-script-cs build script is a Cargo implementation target with no independent target selector; it is excluded from target-level test coverage.",
    },
    ExclusionRow {
        package: "acacia-terrain",
        target: "build-script-build",
        target_kind: "custom-build",
        target_class: "custom-build",
        rationale: "acacia-terrain build script is a Cargo implementation target with no independent target selector; it is excluded from target-level test coverage.",
    },
    ExclusionRow {
        package: "acacia-terrain2d",
        target: "build-script-build",
        target_kind: "custom-build",
        target_class: "custom-build",
        rationale: concat!(
            "acacia-terrain2d build script is a Cargo implementation target with no ",
            "independent target selector; it is excluded from target-level test coverage.",
        ),
    },
    ExclusionRow {
        package: "acacia-terrain2d-editor",
        target: "build-script-build",
        target_kind: "custom-build",
        target_class: "custom-build",
        rationale: "acacia-terrain2d-editor build script compiles acacia-terrain2d PointOverlay HTML and local CSS into embedded OUT_DIR assets; it has no independent Cargo target selector and only this implementation target is excluded from target-level correctness mapping.",
    },
    ExclusionRow {
        package: "acacia-terrain3d-ffi",
        target: "build-script-build",
        target_kind: "custom-build",
        target_class: "custom-build",
        rationale: concat!(
            "acacia-terrain3d-ffi build script exports acacia_* native symbols from Linux ",
            "test executables and has no independent Cargo target selector; only this ",
            "implementation target is excluded from target-level correctness mapping.",
        ),
    },
    ExclusionRow {
        package: "acacia-tilemap",
        target: "build-script-build",
        target_kind: "custom-build",
        target_class: "custom-build",
        rationale: "acacia-tilemap build script is a Cargo implementation target with no independent target selector; it is excluded from target-level test coverage.",
    },
    ExclusionRow {
        package: "acacia-tilemap3d-editor",
        target: "build-script-build",
        target_kind: "custom-build",
        target_class: "custom-build",
        rationale: "acacia-tilemap3d-editor build script compiles acacia-tilemap3d Palette HTML and local CSS into embedded OUT_DIR assets; it has no independent Cargo target selector and only this implementation target is excluded from target-level correctness mapping.",
    },
    ExclusionRow {
        package: "acacia-timeline-editor",
        target: "build-script-build",
        target_kind: "custom-build",
        target_class: "custom-build",
        rationale: "acacia-timeline-editor build script exports acacia_* native symbols from Linux test executables and has no independent Cargo target selector; only this implementation target is excluded from target-level correctness mapping.",
    },
    ExclusionRow {
        package: "acacia-ui-editor",
        target: "build-script-build",
        target_kind: "custom-build",
        target_class: "custom-build",
        rationale: concat!(
            "acacia-ui-editor build script compiles the acacia-ui live debugger HTML into ",
            "embedded OUT_DIR assets when shell is enabled; it has no independent Cargo target ",
            "selector and only this implementation target is excluded from target-level ",
            "correctness mapping.",
        ),
    },
    ExclusionRow {
        package: "acacia-ui-ffi",
        target: "build-script-build",
        target_kind: "custom-build",
        target_class: "custom-build",
        rationale: concat!(
            "acacia-ui-ffi build script exports acacia_* native symbols from Linux test ",
            "executables and has no independent Cargo target selector; only this ",
            "implementation target is excluded from target-level correctness mapping.",
        ),
    },
    ExclusionRow {
        package: "acacia-ui-paint",
        target: "build-script-build",
        target_kind: "custom-build",
        target_class: "custom-build",
        rationale: "acacia-ui-paint build script is a Cargo implementation target with no independent target selector; it is excluded from target-level test coverage.",
    },
    ExclusionRow {
        package: "acacia-vfx",
        target: "build-script-build",
        target_kind: "custom-build",
        target_class: "custom-build",
        rationale: "acacia-vfx build script is a Cargo implementation target with no independent target selector; it is excluded from target-level test coverage.",
    },
    ExclusionRow {
        package: "acacia-video-ffmpeg",
        target: "build-script-build",
        target_kind: "custom-build",
        target_class: "custom-build",
        rationale: concat!(
            "acacia-video-ffmpeg build script links the FFmpeg libraries of the bindings' major ",
            "versions by name on Linux; it has no independent Cargo target selector and only this ",
            "implementation target is excluded from target-level correctness mapping.",
        ),
    },
    ExclusionRow {
        package: "acacia-water",
        target: "build-script-build",
        target_kind: "custom-build",
        target_class: "custom-build",
        rationale: concat!(
            "acacia-water build script mirrors the workspace shaders tree into OUT_DIR as ",
            "minified WGSL that its water shader registry embeds; it has no independent ",
            "Cargo target selector and only this implementation target is excluded from ",
            "target-level correctness mapping.",
        ),
    },
    ExclusionRow {
        package: "acacia-xatlas",
        target: "build-script-build",
        target_kind: "custom-build",
        target_class: "custom-build",
        rationale: "acacia-xatlas build script validates the pinned vendor sources and compiles its native bridge/archive with deterministic math settings; it has no independent Cargo target selector and only this implementation target is excluded from target-level correctness mapping.",
    },
    ExclusionRow {
        package: "acacia-zone-editor",
        target: "build-script-build",
        target_kind: "custom-build",
        target_class: "custom-build",
        rationale: concat!(
            "acacia-zone-editor build script compiles zone inspector and debugger HTML ",
            "plus gizmo images into embedded OUT_DIR assets when shell is enabled; it has ",
            "no independent Cargo target selector and only this implementation target is ",
            "excluded from target-level correctness mapping.",
        ),
    },
];

pub(super) fn completeness_exclusions(targets: &CargoInventory) -> Result<Vec<CompletenessExclusion>, String> {
    let mut rows = CUSTOM_BUILD_EXCLUSIONS
        .iter()
        .chain(RELEASE_SCOPE_EXCLUSIONS)
        .chain(BENCHMARK_EXCLUSIONS)
        .copied()
        .collect::<Vec<_>>();
    rows.sort_by_key(|row| row.identity());
    build_exclusions(&rows, targets)
}

fn build_exclusions(rows: &[ExclusionRow], targets: &CargoInventory) -> Result<Vec<CompletenessExclusion>, String> {
    let live = live_targets(targets);
    let mut previous = None;
    let mut ledger_targets = BTreeSet::new();
    let mut custom_build_ledger_targets = BTreeSet::new();
    let mut exclusions = Vec::with_capacity(rows.len());
    for row in rows {
        let identity = row.identity();
        if let Some(previous) = previous.as_ref()
            && previous >= &identity
        {
            return Err(format!(
                "custom-build exclusion ledger must be strictly sorted and unique; `{}` follows `{}`",
                describe(&identity),
                describe(previous)
            ));
        }
        previous = Some(identity.clone());
        validate_row(row, &identity)?;
        let (package, target) = live.get(&identity).copied().ok_or_else(|| {
            format!(
                "custom-build exclusion ledger contains stale target `{}`",
                describe(&identity)
            )
        })?;
        if !ledger_targets.insert(identity.clone()) {
            return Err(format!(
                "formal exclusion ledger repeats target `{}`",
                describe(&identity)
            ));
        }
        if identity.target_class == "custom-build" {
            custom_build_ledger_targets.insert(identity);
        }
        exclusions.push(CompletenessExclusion::new(
            target_subject(package, target)?,
            row.rationale,
        ));
    }

    let live_targets = live
        .keys()
        .filter(|identity| identity.target_class == "custom-build")
        .cloned()
        .collect::<BTreeSet<_>>();
    if custom_build_ledger_targets != live_targets {
        let missing = live_targets
            .difference(&custom_build_ledger_targets)
            .map(describe)
            .collect::<Vec<_>>();
        let extra = custom_build_ledger_targets
            .difference(&live_targets)
            .map(describe)
            .collect::<Vec<_>>();
        return Err(format!(
            "custom-build exclusion ledger must match live Cargo targets exactly; missing={missing:?}, extra={extra:?}"
        ));
    }
    Ok(exclusions)
}

fn live_targets(inventory: &CargoInventory) -> BTreeMap<ExclusionIdentity, (&str, &InventoryTarget)> {
    inventory
        .packages
        .iter()
        .flat_map(|(package, inventory)| {
            inventory.targets.iter().map(move |target| {
                (
                    ExclusionIdentity {
                        package: package.clone(),
                        target: target.name.clone(),
                        target_kind: target.target_kind.clone(),
                        target_class: target_class(&target.kind).to_owned(),
                    },
                    (package.as_str(), target),
                )
            })
        })
        .collect()
}

fn validate_row(row: &ExclusionRow, identity: &ExclusionIdentity) -> Result<(), String> {
    let rationale = row.rationale;
    let canonical = !rationale.is_empty()
        && rationale == rationale.trim()
        && !rationale.chars().any(char::is_control)
        && rationale.contains(row.package)
        && if identity.target_class == "custom-build" {
            identity.target_kind == "custom-build" && rationale.contains("build script")
        } else {
            rationale.contains(row.target) && rationale.contains("excluded")
        };
    if !canonical {
        return Err(format!(
            "formal exclusion `{}` requires a canonical subject-specific rationale",
            describe(identity)
        ));
    }
    Ok(())
}

impl ExclusionRow {
    fn identity(self) -> ExclusionIdentity {
        ExclusionIdentity {
            package: self.package.to_owned(),
            target: self.target.to_owned(),
            target_kind: self.target_kind.to_owned(),
            target_class: self.target_class.to_owned(),
        }
    }
}

fn describe(identity: &ExclusionIdentity) -> String {
    format!(
        "{}:{}:{}:{}",
        identity.package, identity.target_class, identity.target_kind, identity.target
    )
}

#[cfg(test)]
#[path = "../../tests/formal/inventory/exclusions/mod.rs"]
mod tests;
