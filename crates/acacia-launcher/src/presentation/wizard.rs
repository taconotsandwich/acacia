use std::collections::BTreeSet;

use acacia_engine_packages::{EditorPackageBuildManifest, host_platform_package_id};

use super::LauncherController;
use crate::LauncherError;
use crate::project::{
    ProjectInfo, ProjectPackageInfo, create_project_from_template, create_project_with_git, default_template_id,
    package_options_for_selection_with_editor_manifest, packages_for_template, slug_from_project_name,
};

#[derive(Default)]
pub struct ProjectWizard {
    pub open: bool,
    pub template_id: String,
    packages: BTreeSet<String>,
    package_options: Vec<ProjectPackageInfo>,
    pub filter: String,
    /// Leave the new project without a git repository.
    pub skip_git_init: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PackageChoiceRow {
    pub id: String,
    pub name: String,
    pub description: String,
    pub domain: String,
    pub state: String,
    pub action: String,
    pub requested: bool,
    pub enabled: bool,
    pub editable: bool,
    pub is_header: bool,
}

impl ProjectWizard {
    pub fn rows(&self) -> Vec<PackageChoiceRow> {
        build_create_package_rows(self)
    }

    fn refresh(&mut self, manifest: Option<&EditorPackageBuildManifest>) {
        self.package_options = package_options_for_selection_with_editor_manifest(
            &self.packages.iter().cloned().collect::<Vec<_>>(),
            manifest,
        )
        .unwrap_or_default();
    }
}

impl LauncherController {
    /// Open the new project form on the default template, with this host's
    /// platform package added to the template's packages so the project
    /// builds for the machine it was made on.
    pub fn start_create(&mut self) -> Result<(), LauncherError> {
        self.wizard = ProjectWizard {
            open: true,
            ..Default::default()
        };
        let loaded = default_template_id().and_then(|id| packages_for_template(&id).map(|packages| (id, packages)));
        if let Ok((id, packages)) = &loaded {
            self.wizard.template_id = id.clone();
            self.wizard.packages = packages.iter().cloned().collect();
        }
        self.wizard.packages.insert(host_platform_package_id().into());
        self.wizard.refresh(self.editor_manifest.as_ref());
        loaded.map(|_| ())
    }

    pub fn cancel_create(&mut self) {
        self.wizard.open = false;
    }

    pub fn apply_template(&mut self, id: &str) -> Result<(), LauncherError> {
        let packages = packages_for_template(id)?;
        self.wizard.packages = packages.into_iter().collect();
        self.wizard.template_id = id.into();
        self.wizard.refresh(self.editor_manifest.as_ref());
        Ok(())
    }

    pub fn toggle_package(&mut self, id: &str, enabled: bool) -> bool {
        if !self
            .wizard
            .package_options
            .iter()
            .any(|package| package.id == id && package.editable && package.supported)
        {
            return false;
        }
        if enabled {
            self.wizard.packages.insert(id.into());
        } else {
            self.wizard.packages.remove(id);
        }
        self.wizard.template_id.clear();
        self.wizard.refresh(self.editor_manifest.as_ref());
        true
    }

    /// Whether the new project starts as a git repository.
    pub fn set_git_init(&mut self, init: bool) {
        self.wizard.skip_git_init = !init;
    }

    pub fn filter_packages(&mut self, filter: &str) {
        self.wizard.filter = filter.into();
    }

    pub fn preview_project_path(&self, name: &str) -> String {
        match slug_from_project_name(name) {
            Ok(slug) => format!(
                "Will be created as \"{slug}\" at {}",
                self.config.project_root.join(&slug).display()
            ),
            Err(error) => error.to_string(),
        }
    }

    /// Create the project the form describes. A template whose packages are
    /// still its own is copied as it ships; any other set, the template's
    /// with the host platform among them, is scaffolded from its packages.
    pub fn create(&mut self, name: &str) -> Result<ProjectInfo, LauncherError> {
        let wizard = &self.wizard;
        let as_shipped = !wizard.template_id.is_empty()
            && packages_for_template(&wizard.template_id)?
                .into_iter()
                .collect::<BTreeSet<_>>()
                == wizard.packages;
        let project = if as_shipped {
            create_project_from_template(
                &self.store,
                &mut self.config,
                name,
                &wizard.template_id,
                wizard.skip_git_init,
            )
        } else {
            create_project_with_git(
                &self.store,
                &mut self.config,
                name,
                &wizard.packages.iter().cloned().collect::<Vec<_>>(),
                wizard.skip_git_init,
            )
        }?;
        self.wizard.open = false;
        self.selected = Some(project.path.clone());
        self.refresh();
        Ok(project)
    }
}

/// Display order for the wizard's package list. Platform sits right after
/// Core: it is the one selection that unlocks File > Build in the editor, but
/// the raw catalog order buries it after ~19 feature rows.
const PACKAGE_GROUP_ORDER: [&str; 5] = ["Core", "Platform", "Build", "Feature", "Tooling"];

pub fn package_group_header(domain: &str) -> String {
    match domain {
        "Platform" => "Platform target (required for File > Build)".to_string(),
        other => other.to_string(),
    }
}

/// Build the wizard's package rows grouped by domain (Core, Platform, Build,
/// Feature, Tooling) with a non-interactive header row per non-empty group, optionally
/// narrowed by a case-insensitive substring filter over id/name/description.
/// Package choices retain their catalog id through filtering and grouping.
fn build_create_package_rows(state: &ProjectWizard) -> Vec<PackageChoiceRow> {
    let filter = state.filter.trim().to_lowercase();
    let matches = |package: &ProjectPackageInfo| {
        filter.is_empty()
            || package.id.to_lowercase().contains(&filter)
            || package.display_name.to_lowercase().contains(&filter)
            || package.description.to_lowercase().contains(&filter)
    };

    let mut rows = Vec::new();
    for group in PACKAGE_GROUP_ORDER {
        let members = state
            .package_options
            .iter()
            .filter(|package| package.domain == group && matches(package));
        let mut members = members.peekable();
        if members.peek().is_none() {
            continue;
        }
        rows.push(PackageChoiceRow {
            id: String::new(),
            name: package_group_header(group),
            description: String::new(),
            domain: String::new(),
            state: String::new(),
            action: String::new(),
            requested: false,
            enabled: false,
            editable: false,
            is_header: true,
        });
        for package in members {
            rows.push(package_row(package));
        }
    }
    rows
}

pub fn package_row(package: &ProjectPackageInfo) -> PackageChoiceRow {
    PackageChoiceRow {
        id: package.id.clone(),
        name: package.display_name.clone(),
        description: package.description.clone(),
        domain: package.domain.clone(),
        state: package_state(package).into(),
        action: package_action(package).into(),
        requested: package.requested,
        enabled: package.enabled,
        editable: package.editable,
        is_header: false,
    }
}

pub fn package_state(package: &ProjectPackageInfo) -> &'static str {
    if !package.supported {
        "Unsupported"
    } else if !package.editable {
        "Required"
    } else if package.requested {
        "Selected"
    } else if package.enabled {
        "Dependency"
    } else if package.editable {
        "Available"
    } else {
        "Required"
    }
}

pub fn package_action(package: &ProjectPackageInfo) -> &'static str {
    if !package.supported {
        ""
    } else if !package.editable {
        // The only non-editable-but-supported rows are `kind = "required"`
        // packages (e.g. Acacia Core): always on, never a user choice. Give
        // them a static label instead of a blank button so the row doesn't
        // look broken.
        if package.enabled { "Included" } else { "Unavailable" }
    } else if package.requested {
        "Remove"
    } else if package.enabled {
        // Pulled in only because another selected package depends on it;
        // there is nothing to "Add" since it is already active.
        ""
    } else {
        "Add"
    }
}

#[cfg(test)]
#[path = "../tests/presentation/wizard.rs"]
mod tests;
