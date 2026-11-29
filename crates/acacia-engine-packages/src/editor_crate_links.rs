//! The editor app, editor CLI and play child link their packages' editor crates
//! through generated modules of feature-gated registration calls, kept in step
//! with the catalog by `just packages sync --write`. The roots that build a play
//! backend, the play child and the acceptance harness, also get a generated
//! table of the packages they link, for the backend's preflight.

use std::{collections::BTreeMap, path::Path};

use crate::{
    CargoFeatureContext, EnginePackageSpec, catalog, editor_plugin_name,
    feature_sync::EnginePackageSyncReport,
};

/// The generated module of the editor app.
pub const EDITOR_CRATE_LINKS_PATH: &str = "crates/acacia-editor-app/src/package_editors.rs";
pub const EDITOR_CLI_CRATE_LINKS_PATH: &str = "crates/acacia-editor-cli/src/package_editors.rs";
pub const PLAY_CHILD_CRATE_LINKS_PATH: &str = "crates/acacia-play-child/src/package_editors.rs";
/// The generated table of the packages the acceptance harness links.
const ACCEPTANCE_LINKED_PACKAGES_PATH: &str = "crates/acacia-acceptance/src/linked_packages.rs";

/// The source of the generated module for the packages of the catalog.
pub fn editor_crate_links_source(context: CargoFeatureContext) -> String {
    let mut source = editor_crate_links_for(catalog(), context);
    if context == CargoFeatureContext::PlayChild {
        source.push('\n');
        source.push_str(&linked_packages_for(catalog(), context));
    }
    source
}

/// The generated module of the packages the acceptance harness links.
fn acceptance_linked_packages_source() -> String {
    format!(
        "{}\n{}",
        editor_crate_links_for(catalog(), CargoFeatureContext::Acceptance),
        linked_packages_for(catalog(), CargoFeatureContext::Acceptance)
    )
}

/// A `LINKED_PACKAGES` table of every package of `specs` that has features in
/// `context`, each under them, so the play backend a root builds admits the
/// packages the root links and refuses the rest by name.
pub(crate) fn linked_packages_for(
    specs: &[EnginePackageSpec],
    context: CargoFeatureContext,
) -> String {
    let mut source = String::from(
        "/// The engine packages this build links, which the play backend it builds\n\
         /// lets a project enable.\n\
         pub const LINKED_PACKAGES: &[&str] = &[\n",
    );
    for spec in specs {
        let features = match context {
            CargoFeatureContext::PlayChild => spec.editor_runtime_features,
            CargoFeatureContext::Acceptance => std::slice::from_ref(&spec.id),
            _ => panic!("linked package tables require a play child or acceptance context"),
        };
        let conditions = features
            .iter()
            .map(|feature| format!("feature = \"{feature}\""))
            .collect::<Vec<_>>();
        let attribute = match conditions.as_slice() {
            [] => continue,
            [condition] => format!("#[cfg({condition})]"),
            conditions => format!("#[cfg(any({}))]", conditions.join(", ")),
        };
        source.push_str(&format!("    {attribute}\n    \"{}\",\n", spec.id));
    }
    source.push_str("];\n");
    source
}

/// Register each editor crate under its package's features.
pub(crate) fn editor_crate_links_for(
    specs: &[EnginePackageSpec],
    context: CargoFeatureContext,
) -> String {
    // A crate shared by several packages links once, under any of their features.
    let mut links: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for spec in specs {
        let (crates, features): (Vec<_>, _) = match context {
            CargoFeatureContext::EditorApp => {
                (spec.editor_crates.to_vec(), spec.editor_app_features)
            }
            // The CLI serves the routes of the editor crates its package
            // entries depend on.
            CargoFeatureContext::EditorCli => (
                spec.editor_crates
                    .iter()
                    .copied()
                    .filter(|editor_crate| {
                        spec.editor_cli_feature_entries
                            .contains(&format!("dep:{editor_crate}").as_str())
                    })
                    .collect(),
                spec.editor_features,
            ),
            CargoFeatureContext::PlayChild => (
                spec.editor_runtime_crates.to_vec(),
                spec.editor_runtime_features,
            ),
            CargoFeatureContext::Acceptance => (
                spec.editor_crates
                    .iter()
                    .copied()
                    .filter(|editor_crate| {
                        spec.acceptance_feature_entries
                            .contains(&format!("dep:{editor_crate}").as_str())
                    })
                    .collect(),
                std::slice::from_ref(&spec.id),
            ),
            _ => {
                panic!("editor crate links require an editor app, editor CLI or play child context")
            }
        };
        for editor_crate in crates {
            let conditions = links.entry(editor_plugin_name(editor_crate)).or_default();
            for feature in features {
                let condition = format!("feature = \"{feature}\"");
                if !conditions.contains(&condition) {
                    conditions.push(condition);
                }
            }
        }
    }
    let mut source = String::from(
        "// Generated by `just packages sync --write` from crates/acacia-engine-packages/catalog/packages.toml.\n",
    );
    source.push_str(match context {
        CargoFeatureContext::EditorApp => "// Each engine package's editor crates link into the editor with the\n\
            // package's editor feature, so their extensions reach its declaration tables.\n",
        CargoFeatureContext::EditorCli => "// Each engine package's route-serving editor crates link into the editor CLI\n\
            // with the package's editor feature, so their routes reach its registry.\n",
        CargoFeatureContext::PlayChild => "// Each engine package's editor runtime crates link into the play child with\n\
            // the package's play child feature, so their inspection providers reach its registry.\n",
        CargoFeatureContext::Acceptance => "// Register the package editors linked by the acceptance features.\n",
        _ => panic!("editor crate links require an editor app, editor CLI or play child context"),
    });
    if context == CargoFeatureContext::Acceptance {
        source.push_str("#[cfg(not(test))]\n");
    }
    source.push_str(
        "pub(crate) fn register(_registry: &mut acacia_editor_protocol::EditorRegistry) {\n",
    );
    for (name, conditions) in links {
        let attribute = match conditions.as_slice() {
            [condition] => format!("    #[cfg({condition})]"),
            conditions => {
                let line = format!("    #[cfg(any({}))]", conditions.join(", "));
                // rustfmt breaks a cfg past 100 columns into a condition a line.
                if line.len() <= 100 {
                    line
                } else {
                    format!(
                        "    #[cfg(any(\n        {}\n    ))]",
                        conditions.join(",\n        ")
                    )
                }
            }
        };
        if context == CargoFeatureContext::Acceptance {
            source.push_str("    #[cfg(unix)]\n");
        }
        source.push_str(&format!("{attribute}\n    {name}::register(_registry);\n"));
    }
    source.push_str("}\n");
    source
}

pub(crate) fn sync_reports(
    root: &Path,
    write: bool,
) -> Result<Vec<EnginePackageSyncReport>, String> {
    [
        (
            CargoFeatureContext::EditorApp,
            EDITOR_CRATE_LINKS_PATH,
            "editor-crate-links",
        ),
        (
            CargoFeatureContext::EditorCli,
            EDITOR_CLI_CRATE_LINKS_PATH,
            "editor-cli-editor-crate-links",
        ),
        (
            CargoFeatureContext::PlayChild,
            PLAY_CHILD_CRATE_LINKS_PATH,
            "play-child-editor-crate-links",
        ),
    ]
    .into_iter()
    .map(|(context, path, name)| {
        sync_report(root, write, editor_crate_links_source(context), path, name)
    })
    .chain(std::iter::once(sync_report(
        root,
        write,
        acceptance_linked_packages_source(),
        ACCEPTANCE_LINKED_PACKAGES_PATH,
        "acceptance-linked-packages",
    )))
    .collect()
}

fn sync_report(
    root: &Path,
    write: bool,
    expected: String,
    path: &str,
    name: &'static str,
) -> Result<EnginePackageSyncReport, String> {
    let path = root.join(path);
    let actual = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(format!("read {}: {error}", path.display())),
    };
    let drift = actual != expected;
    if write && drift {
        std::fs::write(&path, expected)
            .map_err(|error| format!("write {}: {error}", path.display()))?;
    }
    let mut mismatches = Vec::new();
    if drift && !write {
        mismatches.push("generated package links differ; run just packages sync --write".into());
    }
    Ok(EnginePackageSyncReport {
        name,
        manifest: path,
        mismatches,
        updated: write && drift,
    })
}
