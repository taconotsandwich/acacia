//! The project list: the projects an editor has open under Running, the rest
//! under Recent, narrowed by a filter and ordered by a sort.

use std::cmp::Reverse;

use crate::project::ProjectInfo;

/// How the list orders the projects within each section.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ProjectSort {
    /// The most recently opened first; projects never opened come last.
    #[default]
    LastOpened,
    Name,
}

impl ProjectSort {
    pub const ALL: [Self; 2] = [Self::LastOpened, Self::Name];

    /// The key the sort select names this sort by.
    pub fn name(self) -> &'static str {
        match self {
            Self::LastOpened => "last-opened",
            Self::Name => "name",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::LastOpened => "Last opened",
            Self::Name => "Name",
        }
    }
}

/// The section of the list a project falls in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProjectSection {
    Running,
    Recent,
}

impl ProjectSection {
    pub fn label(self) -> &'static str {
        match self {
            Self::Running => "Running",
            Self::Recent => "Recent",
        }
    }
}

/// An editor that has a project open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EditorOpen {
    /// When it finished opening the project, in milliseconds since the Unix
    /// epoch, if it said.
    pub since_ms: Option<u64>,
}

/// One row of the list: a section's header, or a project with the editor
/// that has it open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProjectRow<'a> {
    Header {
        section: ProjectSection,
        count: usize,
    },
    Project {
        project: &'a ProjectInfo,
        open: Option<EditorOpen>,
    },
}

/// What the list shows: the filter typed above it and the sort chosen.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProjectList {
    pub filter: String,
    pub sort: ProjectSort,
}

impl ProjectList {
    /// The rows for `projects`, given the editor `open` says has each open:
    /// each section that has a project matching the filter, its header first.
    pub fn rows<'a>(
        &self,
        projects: &'a [ProjectInfo],
        open: impl Fn(&ProjectInfo) -> Option<EditorOpen>,
    ) -> Vec<ProjectRow<'a>> {
        let mut shown: Vec<_> = projects
            .iter()
            .filter(|project| matches_filter(project, &self.filter))
            .map(|project| (project, open(project)))
            .collect();
        match self.sort {
            ProjectSort::LastOpened => {
                shown.sort_by_key(|(project, _)| (Reverse(project.last_opened_unix), name_key(project)))
            }
            ProjectSort::Name => shown.sort_by_key(|(project, _)| name_key(project)),
        }
        let mut rows = Vec::with_capacity(shown.len() + 2);
        for (section, running) in [(ProjectSection::Running, true), (ProjectSection::Recent, false)] {
            let members: Vec<_> = shown.iter().filter(|(_, open)| open.is_some() == running).collect();
            if members.is_empty() {
                continue;
            }
            rows.push(ProjectRow::Header {
                section,
                count: members.len(),
            });
            rows.extend(
                members
                    .into_iter()
                    .map(|&(project, open)| ProjectRow::Project { project, open }),
            );
        }
        rows
    }
}

/// Whether `project` matches every word of `filter`, ignoring case: a
/// `pkg:<id>` word matches an engine package the project asks for or ends up
/// with, and any other word matches its name or path.
pub fn matches_filter(project: &ProjectInfo, filter: &str) -> bool {
    let name = project.name.to_lowercase();
    let path = project.path.to_string_lossy().to_lowercase();
    filter.split_whitespace().all(|word| {
        let word = word.to_lowercase();
        match word.strip_prefix("pkg:") {
            Some(id) => project
                .requested_engine_packages
                .iter()
                .chain(&project.engine_packages)
                .any(|package| package.to_lowercase().contains(id)),
            None => name.contains(&word) || path.contains(&word),
        }
    })
}

fn name_key(project: &ProjectInfo) -> (String, &std::path::Path) {
    (project.name.to_lowercase(), &project.path)
}

#[cfg(test)]
#[path = "../tests/presentation/list.rs"]
mod tests;
