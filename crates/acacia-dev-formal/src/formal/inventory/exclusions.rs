use std::collections::{BTreeMap, BTreeSet};

use acacia_validation::CompletenessExclusion;

use acacia_dev_catalog::cargo_inventory::{CargoInventory, InventoryTarget};

#[cfg(test)]
use acacia_dev_catalog::cargo_inventory::{InventoryKind, InventoryPackage};

use super::{target_class, target_subject};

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
        package: "acacia-acceptance",
        target: "build-script-build",
        target_kind: "custom-build",
        target_class: "custom-build",
        rationale: "acacia-acceptance build script is a Cargo implementation target with no independent target selector; it is excluded from target-level test coverage.",
    },
    ExclusionRow {
        package: "acacia-acl",
        target: "build-script-build",
        target_kind: "custom-build",
        target_class: "custom-build",
        rationale: "acacia-acl build script checks the vendored ACL and RTM sources and compiles the native bridge; it has no independent target selector and acacia-acl tests exercise its output.",
    },
    ExclusionRow {
        package: "acacia-cli",
        target: "build-script-build",
        target_kind: "custom-build",
        target_class: "custom-build",
        rationale: "acacia-cli build script is a Cargo implementation target with no independent target selector; it is excluded from target-level test coverage.",
    },
    ExclusionRow {
        package: "acacia-editor-host",
        target: "build-script-build",
        target_kind: "custom-build",
        target_class: "custom-build",
        rationale: "acacia-editor-host build script is a Cargo implementation target with no independent target selector; it is excluded from target-level test coverage.",
    },
    ExclusionRow {
        package: "acacia-editor-runtime",
        target: "build-script-build",
        target_kind: "custom-build",
        target_class: "custom-build",
        rationale: "acacia-editor-runtime build script is a Cargo implementation target with no independent target selector; it is excluded from target-level test coverage.",
    },
    ExclusionRow {
        package: "acacia-editor-ui",
        target: "build-script-build",
        target_kind: "custom-build",
        target_class: "custom-build",
        rationale: "acacia-editor-ui build script exports acacia_* native symbols from Linux test executables and has no independent Cargo target selector; only this implementation target is excluded from target-level correctness mapping.",
    },
    ExclusionRow {
        package: "acacia-engine-identity",
        target: "build-script-build",
        target_kind: "custom-build",
        target_class: "custom-build",
        rationale: "acacia-engine-identity build script captures source or supplied engine provenance into compile-time environment values; it has no independent target selector and is excluded from target-level test coverage.",
    },
    ExclusionRow {
        package: "acacia-graph-editor",
        target: "build-script-build",
        target_kind: "custom-build",
        target_class: "custom-build",
        rationale: "acacia-graph-editor build script compiles acacia-graph editor-assets HTML and local CSS into embedded OUT_DIR assets; it has no independent Cargo target selector and only this implementation target is excluded from target-level correctness mapping.",
    },
    ExclusionRow {
        package: "acacia-graph-view-ui",
        target: "build-script-build",
        target_kind: "custom-build",
        target_class: "custom-build",
        rationale: "acacia-graph-view-ui build script compiles the embedded HTML and CSS into graph-view.uic during Cargo package builds; it has no independent target selector and is excluded from target-level test coverage.",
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
        package: "acacia-package-editor-fixture",
        target: "build-script-build",
        target_kind: "custom-build",
        target_class: "custom-build",
        rationale: "acacia-package-editor-fixture build script compiles fixture-package editor HTML and local CSS into embedded OUT_DIR assets; it has no independent Cargo target selector and only this implementation target is excluded from target-level correctness mapping.",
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
        package: "acacia-terrain-editor",
        target: "build-script-build",
        target_kind: "custom-build",
        target_class: "custom-build",
        rationale: "acacia-terrain-editor build script compiles acacia-terrain2d PointOverlay HTML and local CSS into embedded OUT_DIR assets; it has no independent Cargo target selector and only this implementation target is excluded from target-level correctness mapping.",
    },
    ExclusionRow {
        package: "acacia-tilemap",
        target: "build-script-build",
        target_kind: "custom-build",
        target_class: "custom-build",
        rationale: "acacia-tilemap build script is a Cargo implementation target with no independent target selector; it is excluded from target-level test coverage.",
    },
    ExclusionRow {
        package: "acacia-tilemap-editor",
        target: "build-script-build",
        target_kind: "custom-build",
        target_class: "custom-build",
        rationale: "acacia-tilemap-editor build script compiles acacia-tilemap3d Palette HTML and local CSS into embedded OUT_DIR assets; it has no independent Cargo target selector and only this implementation target is excluded from target-level correctness mapping.",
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
        package: "acacia-xatlas",
        target: "build-script-build",
        target_kind: "custom-build",
        target_class: "custom-build",
        rationale: "acacia-xatlas build script validates the pinned vendor sources and compiles its native bridge/archive with deterministic math settings; it has no independent Cargo target selector and only this implementation target is excluded from target-level correctness mapping.",
    },
];

const RELEASE_SCOPE_EXCLUSIONS: &[ExclusionRow] = &[
    ExclusionRow {
        package: "acacia-boot-linkcheck",
        target: "acacia-runtime-desktop-probe",
        target_kind: "bin",
        target_class: "binary",
        rationale: "acacia-boot-linkcheck binary `acacia-runtime-desktop-probe` is excluded from source-level correctness mapping because it contains only entry and manifest stubs; the desktop_probe integration tests execute the real image and exit-code assertions.",
    },
    ExclusionRow {
        package: "acacia-boot-linkcheck",
        target: "acacia-runtime-linkcheck",
        target_kind: "bin",
        target_class: "binary",
        rationale: "acacia-boot-linkcheck binary `acacia-runtime-linkcheck` is excluded from source-level correctness mapping because it contains only firmware entry and hook stubs; the bare_link integration tests inspect the linked ELF and its exported ABI.",
    },
    ExclusionRow {
        package: "acacia-boot-linkcheck",
        target: "acacia-runtime-qemu",
        target_kind: "bin",
        target_class: "binary",
        rationale: "acacia-boot-linkcheck binary `acacia-runtime-qemu` is excluded from source-level correctness mapping because it is a firmware entry target; the qemu_boot integration tests boot that exact ELF with real and corrupt content images and assert serial and exit status behavior.",
    },
    ExclusionRow {
        package: "acacia-boot-linkcheck",
        target: "acacia_boot_linkcheck",
        target_kind: "lib",
        target_class: "library",
        rationale: "acacia-boot-linkcheck library `acacia_boot_linkcheck` unit tests are excluded from correctness evidence because the library has none; the no-std tier's bare_link, qemu_boot and desktop_probe integration tests build and run its firmware artifacts.",
    },
    ExclusionRow {
        package: "acacia-ecs",
        target: "ecs_bench",
        target_kind: "bench",
        target_class: "benchmark",
        rationale: "acacia-ecs benchmark `ecs_bench` is excluded from correctness evidence because it measures performance without a qualifying correctness oracle.",
    },
    ExclusionRow {
        package: "acacia-ecs",
        target: "schedule_bench",
        target_kind: "bench",
        target_class: "benchmark",
        rationale: "acacia-ecs benchmark `schedule_bench` is excluded from correctness evidence because Criterion timing output carries no correctness oracle and no libtest identity ledger for scheduler execution, so a zero Cargo exit cannot qualify it as correctness evidence.",
    },
    ExclusionRow {
        package: "acacia-ecs",
        target: "transform_scale",
        target_kind: "bench",
        target_class: "benchmark",
        rationale: "acacia-ecs benchmark `transform_scale` is excluded from correctness evidence because it measures performance without a qualifying correctness oracle.",
    },
    ExclusionRow {
        package: "acacia-editor-ui",
        target: "editor-perf",
        target_kind: "example",
        target_class: "example",
        rationale: "acacia-editor-ui example `editor-perf` is excluded from libtest correctness evidence because it is the `just perf` measuring binary; gpu.editor-perf executes its scenarios and report through the `editor_perf` test target that shares its modules, while Cargo test does not execute this example main.",
    },
    ExclusionRow {
        package: "acacia-editor-ui",
        target: "hierarchy-driver",
        target_kind: "example",
        target_class: "example",
        rationale: "acacia-editor-ui example `hierarchy-driver` is excluded from libtest correctness evidence because it is the acceptance hierarchy callback driver; acceptance.fixture-editor-ui-driver builds it and acceptance.automated-editor-scenarios executes it through the reviewed hierarchy scenarios with strict NDJSON evidence, while Cargo test does not execute this example main.",
    },
    ExclusionRow {
        package: "acacia-gpu",
        target: "gpu_hot_paths",
        target_kind: "bench",
        target_class: "benchmark",
        rationale: "acacia-gpu benchmark `gpu_hot_paths` is excluded from correctness evidence because it measures performance without a qualifying correctness oracle.",
    },
    ExclusionRow {
        package: "acacia-loader",
        target: "eviction",
        target_kind: "bench",
        target_class: "benchmark",
        rationale: "acacia-loader benchmark `eviction` is a manual Criterion timing experiment excluded from release correctness evidence; its workload sanity assertions have no qualifying libtest identity ledger, while the eviction_contract integration tests supply the LRU correctness oracle.",
    },
    ExclusionRow {
        package: "acacia-loader",
        target: "eviction_allocations",
        target_kind: "bench",
        target_class: "benchmark",
        rationale: "acacia-loader benchmark `eviction_allocations` is a manual allocation experiment excluded from release correctness evidence; its JSON measurements and workload sanity assertions have no qualifying libtest identity ledger, while the eviction_contract integration tests supply the LRU correctness oracle.",
    },
    ExclusionRow {
        package: "acacia-navigation-core",
        target: "navigation_hot_paths",
        target_kind: "bench",
        target_class: "benchmark",
        rationale: "acacia-navigation-core benchmark `navigation_hot_paths` is excluded from correctness evidence because it measures performance without a qualifying correctness oracle.",
    },
    ExclusionRow {
        package: "acacia-net",
        target: "authority_validation",
        target_kind: "bench",
        target_class: "benchmark",
        rationale: "acacia-net benchmark `authority_validation` is excluded from correctness evidence because it measures performance without a qualifying correctness oracle.",
    },
    ExclusionRow {
        package: "acacia-net",
        target: "replication_delta_dense",
        target_kind: "bench",
        target_class: "benchmark",
        rationale: "acacia-net benchmark `replication_delta_dense` is excluded from correctness evidence because it measures performance without a qualifying correctness oracle.",
    },
    ExclusionRow {
        package: "acacia-net",
        target: "replication_sparse",
        target_kind: "bench",
        target_class: "benchmark",
        rationale: "acacia-net benchmark `replication_sparse` is excluded from correctness evidence because it measures performance without a qualifying correctness oracle.",
    },
    ExclusionRow {
        package: "acacia-net",
        target: "smoke",
        target_kind: "example",
        target_class: "example",
        rationale: "acacia-net example `smoke` is excluded from correctness evidence because an example executable is not a qualifying test oracle.",
    },
    ExclusionRow {
        package: "acacia-pkg",
        target: "resolver_cycles",
        target_kind: "bench",
        target_class: "benchmark",
        rationale: "acacia-pkg benchmark `resolver_cycles` is excluded from correctness evidence because it measures performance without a qualifying correctness oracle.",
    },
    ExclusionRow {
        package: "acacia-play-child",
        target: "controlled-play-child",
        target_kind: "example",
        target_class: "example",
        rationale: "acacia-play-child example `controlled-play-child` is excluded from libtest correctness evidence because it is the controlled-clock Play child of the project frame comparison; editor.controlled-play-child-fixture builds it and gpu.project-frames drives it through an editor session's Play and compares its frames with the built player's, while Cargo test does not execute this example main.",
    },
    ExclusionRow {
        package: "acacia-render3d",
        target: "frame_preparation",
        target_kind: "bench",
        target_class: "benchmark",
        rationale: "acacia-render3d benchmark `frame_preparation` is excluded from correctness evidence because it measures performance without a qualifying correctness oracle.",
    },
    ExclusionRow {
        package: "acacia-scripting-core",
        target: "script_command_queue",
        target_kind: "bench",
        target_class: "benchmark",
        rationale: "acacia-scripting-core benchmark `script_command_queue` is excluded from correctness evidence because it measures performance without a qualifying correctness oracle.",
    },
    ExclusionRow {
        package: "acacia-scripting-ffi",
        target: "dispatch_index",
        target_kind: "bench",
        target_class: "benchmark",
        rationale: "acacia-scripting-ffi benchmark `dispatch_index` is excluded from correctness evidence because it measures performance without a qualifying correctness oracle.",
    },
    ExclusionRow {
        package: "acacia-shader-aot",
        target: "bake_player_library",
        target_kind: "example",
        target_class: "example",
        rationale: "acacia-shader-aot example `bake_player_library` is excluded as a producer of player shader artifacts; runtime GPU oracles execute the baked library and supply correctness evidence.",
    },
    ExclusionRow {
        package: "acacia-shader-aot",
        target: "generate_compute_fixtures",
        target_kind: "example",
        target_class: "example",
        rationale: "acacia-shader-aot example `generate_compute_fixtures` is excluded from release correctness evidence because it manually rewrites baked compute test artifacts; the required acacia-gpu library step executes the generated fixtures and supplies runtime compute evidence.",
    },
    ExclusionRow {
        package: "acacia-shader-aot",
        target: "render_pass_costs",
        target_kind: "bench",
        target_class: "benchmark",
        rationale: "acacia-shader-aot benchmark `render_pass_costs` is excluded from correctness evidence because it measures performance without a qualifying correctness oracle.",
    },
    ExclusionRow {
        package: "acacia-terrain",
        target: "terrain_hot_paths",
        target_kind: "bench",
        target_class: "benchmark",
        rationale: "acacia-terrain benchmark `terrain_hot_paths` is excluded from correctness evidence because it measures performance without a qualifying correctness oracle.",
    },
    ExclusionRow {
        package: "acacia-tilemap",
        target: "collision_regeneration",
        target_kind: "bench",
        target_class: "benchmark",
        rationale: "acacia-tilemap benchmark `collision_regeneration` is excluded from correctness evidence because it measures performance without a qualifying correctness oracle.",
    },
    ExclusionRow {
        package: "acacia-ui",
        target: "platform_conformance",
        target_kind: "example",
        target_class: "example",
        rationale: "acacia-ui example `platform_conformance` is excluded until a qualified verifier step executes its synthetic UI assertions and binds the executable transcript; Cargo test does not execute this example main and cannot establish platform conformance.",
    },
    ExclusionRow {
        package: "acacia-ui-text",
        target: "glyph_digest",
        target_kind: "example",
        target_class: "example",
        rationale: "acacia-ui-text example `glyph_digest` is excluded from libtest correctness evidence because it only prints glyph-mask digests for manual A/B comparison through `just glyph-digest`; it has no fixed pass/fail oracle, and Cargo test does not execute this example main.",
    },
    ExclusionRow {
        package: "acacia-winit",
        target: "ios_scene_lifecycle",
        target_kind: "example",
        target_class: "example",
        rationale: "acacia-winit example `ios_scene_lifecycle` is excluded from correctness evidence because it is the staticlib archive for opt-in packaged UIKit scene-lifecycle QA; it builds only for an iOS target, and a person drives the packaged simulator app.",
    },
    ExclusionRow {
        package: "acacia-winit",
        target: "multi_window",
        target_kind: "example",
        target_class: "example",
        rationale: "acacia-winit example `multi_window` is excluded from correctness evidence because an interactive example executable is not a qualifying test oracle.",
    },
    ExclusionRow {
        package: "acacia-winit",
        target: "native_lifecycle",
        target_kind: "test",
        target_class: "custom-harness",
        rationale: "acacia-winit custom harness `native_lifecycle` is excluded until a qualified verifier step passes --native-window-qa in a desktop session (an app bundle on macOS) and binds its lifecycle output; its default invocation executes no assertions.",
    },
];

pub(super) fn completeness_exclusions(
    targets: &CargoInventory,
) -> Result<Vec<CompletenessExclusion>, String> {
    let mut rows = CUSTOM_BUILD_EXCLUSIONS
        .iter()
        .chain(RELEASE_SCOPE_EXCLUSIONS)
        .copied()
        .collect::<Vec<_>>();
    rows.sort_by_key(|row| row.identity());
    build_exclusions(&rows, targets)
}

fn build_exclusions(
    rows: &[ExclusionRow],
    targets: &CargoInventory,
) -> Result<Vec<CompletenessExclusion>, String> {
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

fn live_targets(
    inventory: &CargoInventory,
) -> BTreeMap<ExclusionIdentity, (&str, &InventoryTarget)> {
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
