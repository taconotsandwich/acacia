//! What a game of one role would not load of the world the editor shows, asked
//! of the rule a build leaves nodes and components out by.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, LazyLock};

use acacia_asset::RuntimeRole;
use acacia_engine_packages::{ResolvedEnginePackages, engine_packages_for_role};
use acacia_fs::file_stamp::{FileStamp, read_if_changed};
use acacia_import::{AuthoringComponents, OutsideComponent, OutsideRole, authoring_components};
use acacia_node::{NodeFile, canonicalize_node_components};
use uuid::Uuid;

use crate::project_capabilities::resolved_engine_packages_for_project;
use crate::state::EditorState;

/// The components of every compiled engine package, assembled for the first
/// role that is viewed or played.
pub(crate) static AUTHORING: LazyLock<AuthoringComponents> = LazyLock::new(authoring_components);

/// Whether a game of `role` runs an engine package, in a project that enables
/// `packages`. Without them every package counts as run.
pub(crate) fn packages_of_role(
    packages: Option<&ResolvedEnginePackages>,
    role: RuntimeRole,
) -> impl Fn(&str) -> bool + use<> {
    let packages = packages.map(|packages| engine_packages_for_role(packages, role.is_server()));
    move |package| {
        packages
            .as_ref()
            .is_none_or(|packages| packages.iter().any(|included| included == package))
    }
}

/// The nodes and components outside the viewed role, each with the sentence
/// that says why, by the node ids and component storage keys the editor uses.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct OutsideWorld {
    nodes: HashMap<String, String>,
    components: HashMap<String, HashMap<String, String>>,
    issues: HashMap<String, String>,
}

impl OutsideWorld {
    fn new(file: &NodeFile, outside: OutsideRole, role: RuntimeRole) -> Self {
        let names: HashMap<Uuid, &str> = file.nodes.iter().map(|node| (node.id, &*node.name)).collect();
        Self {
            nodes: outside
                .nodes
                .iter()
                .map(|(node, named)| {
                    let above = (named != node).then(|| names[named]);
                    (node.to_string(), node_reason(role, above))
                })
                .collect(),
            components: outside
                .components
                .into_iter()
                .map(|(node, components)| {
                    let reasons = components
                        .into_iter()
                        .map(|(key, component)| (key, component_reason(role, component)))
                        .collect();
                    (node.to_string(), reasons)
                })
                .collect(),
            issues: outside
                .issues
                .into_iter()
                .map(|issue| (issue.node.to_string(), issue.message))
                .collect(),
        }
    }

    /// Why the role does not load `node`.
    pub(crate) fn node(&self, node: &str) -> Option<&str> {
        self.nodes.get(node).map(String::as_str)
    }

    /// Why the role does not load the component `node` stores under `key`,
    /// when it loads the node.
    pub(crate) fn component(&self, node: &str, key: &str) -> Option<&str> {
        self.components.get(node)?.get(key).map(String::as_str)
    }

    /// What is wrong with the role each node names, by node.
    pub(crate) fn issues(&self) -> &HashMap<String, String> {
        &self.issues
    }
}

fn other_role(role: RuntimeRole) -> &'static str {
    match role {
        RuntimeRole::Client => RuntimeRole::Server.as_str(),
        RuntimeRole::Server => RuntimeRole::Client.as_str(),
    }
}

/// Why `role` does not load a node, which names the other role itself or is
/// under the node `above` that does.
fn node_reason(role: RuntimeRole, above: Option<&str>) -> String {
    let (role, other) = (role.as_str(), other_role(role));
    match above {
        Some(above) => format!("Not loaded by the {role}: node '{above}' above it is only in the {other}."),
        None => format!("Not loaded by the {role}: this node is only in the {other}."),
    }
}

fn component_reason(role: RuntimeRole, component: OutsideComponent) -> String {
    let (role, other) = (role.as_str(), other_role(role));
    match component.packages {
        None => format!("Not loaded by the {role}: this component is only in the {other}."),
        Some([package]) => format!("Not loaded by the {role}: its package '{package}' is not in the {role}."),
        Some(packages) => format!(
            "Not loaded by the {role}: the {role} has none of its packages: '{}'.",
            packages.join("', '")
        ),
    }
}

/// The last answer, kept until the role, the world or the project's packages
/// change, and what it was asked with.
#[derive(Debug, Default)]
pub(crate) struct RoleView {
    state: RefCell<RoleViewState>,
}

#[derive(Debug, Default)]
struct RoleViewState {
    manifest_stamp: Option<FileStamp>,
    /// The engine packages the project's `<name>.acaprj` enables, or `None`
    /// before one was read, when no component is outside for its package.
    packages: Option<ResolvedEnginePackages>,
    answer: Option<Answer>,
}

#[derive(Debug)]
struct Answer {
    role: RuntimeRole,
    /// The [`EditorState::expanded_revision`] it was asked of.
    revision: u64,
    outside: Arc<OutsideWorld>,
}

impl RoleView {
    pub(crate) fn clear(&self) {
        *self.state.borrow_mut() = RoleViewState::default();
    }

    /// Read the engine packages of the project at `project_dir` again if its
    /// `<name>.acaprj` changed since the last read. A manifest that does not
    /// read leaves the packages as they were.
    pub(crate) fn reread_packages(&self, project_dir: &Path) {
        let Ok(manifest_path) = acacia_project::manifest::find_project_manifest(project_dir) else {
            return;
        };
        let state = &mut *self.state.borrow_mut();
        let read = read_if_changed(&manifest_path, &mut state.manifest_stamp, |_| {
            resolved_engine_packages_for_project(project_dir)
        });
        if let Some(Ok(packages)) = read
            && state.packages.as_ref() != Some(&packages)
        {
            state.packages = Some(packages);
            state.answer = None;
        }
    }

    /// What of `editor`'s world is outside `role`, or `None` without a world
    /// that could be saved.
    pub(crate) fn project(&self, editor: &EditorState, role: RuntimeRole) -> Option<Arc<OutsideWorld>> {
        let state = &mut *self.state.borrow_mut();
        let revision = editor.expanded_revision();
        if let Some(answer) = &state.answer
            && answer.role == role
            && answer.revision == revision
        {
            return Some(Arc::clone(&answer.outside));
        }
        let file = editor.to_expanded_node_file().ok()?;
        // A component no build could pack is left out here; the build says so.
        let (file, _) = canonicalize_node_components(&file, AUTHORING.registry());
        let outside = AUTHORING.outside_role(&file, role, packages_of_role(state.packages.as_ref(), role));
        let outside = Arc::new(OutsideWorld::new(&file, outside, role));
        state.answer = Some(Answer {
            role,
            revision,
            outside: Arc::clone(&outside),
        });
        Some(outside)
    }
}

#[cfg(test)]
#[path = "../tests/presentation/role_view.rs"]
mod tests;
