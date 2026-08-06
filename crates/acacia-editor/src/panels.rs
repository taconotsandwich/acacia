use std::collections::BTreeSet;

use acacia_engine_packages::{ResolvedEnginePackages, PLATFORM_BUILD_PACKAGE};
use thiserror::Error;

use crate::session::EditorRefreshHint;

pub const WORLD_HIERARCHY: &str = "world-hierarchy";
pub const ASSET_STRUCTURE: &str = "asset-structure";
pub const VIEWPORT: &str = "viewport";
pub const ASSET_PREVIEW: &str = "asset-preview";
pub const GAME_VIEW: &str = "game-view";
pub const GRAPH: &str = "graph";
pub const INSPECTOR: &str = "inspector";
pub const ASSETS: &str = "assets";
pub const LOG: &str = "log";
pub const DEBUGGER: &str = "debugger";
pub const PROFILER: &str = "profiler";
pub const TIMELINE: &str = "timeline";
pub const ANIMATION: &str = "animation";
pub const BUILD: &str = "build";
pub const TASKS: &str = "tasks";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PanelRegion {
    Left,
    Center,
    Right,
    Bottom,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PanelRole {
    Structure,
    Render,
    Inspector,
    Tool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PanelOwner {
    Editor,
    ProjectPackage(&'static str),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PanelDescriptor {
    pub id: &'static str,
    pub title: &'static str,
    pub short_title: &'static str,
    pub role: PanelRole,
    pub region: PanelRegion,
    pub closable: bool,
    pub owner: PanelOwner,
    pub refresh: &'static [EditorRefreshHint],
}

pub static PANELS: &[PanelDescriptor] = &[
    PanelDescriptor {
        id: WORLD_HIERARCHY,
        title: "World Hierarchy",
        short_title: "World",
        role: PanelRole::Structure,
        region: PanelRegion::Left,
        closable: true,
        owner: PanelOwner::Editor,
        // sinks.rs: World and History arms.
        refresh: &[EditorRefreshHint::World, EditorRefreshHint::History],
    },
    PanelDescriptor {
        id: ASSET_STRUCTURE,
        title: "Asset Structure",
        short_title: "Struct",
        role: PanelRole::Structure,
        region: PanelRegion::Left,
        closable: true,
        owner: PanelOwner::Editor,
        // sinks.rs: World, History, Inspector, and Assets arms.
        refresh: &[
            EditorRefreshHint::World,
            EditorRefreshHint::History,
            EditorRefreshHint::Inspector,
            EditorRefreshHint::Assets,
        ],
    },
    PanelDescriptor {
        id: VIEWPORT,
        title: "Viewport",
        short_title: "View",
        role: PanelRole::Render,
        region: PanelRegion::Center,
        closable: false,
        owner: PanelOwner::ProjectPackage("acacia-render"),
        // sinks.rs: World and Inspector arms.
        refresh: &[EditorRefreshHint::World, EditorRefreshHint::Inspector],
    },
    PanelDescriptor {
        id: ASSET_PREVIEW,
        title: "Asset Preview",
        short_title: "Preview",
        role: PanelRole::Render,
        region: PanelRegion::Center,
        closable: true,
        owner: PanelOwner::ProjectPackage("acacia-render"),
        // sinks.rs: World, Inspector, and Assets arms.
        refresh: &[
            EditorRefreshHint::World,
            EditorRefreshHint::Inspector,
            EditorRefreshHint::Assets,
        ],
    },
    PanelDescriptor {
        id: GAME_VIEW,
        title: "Game View",
        short_title: "Game",
        role: PanelRole::Render,
        region: PanelRegion::Center,
        closable: true,
        owner: PanelOwner::ProjectPackage("acacia-render"),
        // sinks.rs: no sync_hints arm.
        refresh: &[],
    },
    PanelDescriptor {
        id: GRAPH,
        title: "Graph",
        short_title: "Graph",
        role: PanelRole::Render,
        region: PanelRegion::Center,
        closable: true,
        owner: PanelOwner::ProjectPackage("acacia-graph"),
        // sinks.rs: no sync_hints arm.
        refresh: &[],
    },
    PanelDescriptor {
        id: INSPECTOR,
        title: "Inspector",
        short_title: "Inspect",
        role: PanelRole::Inspector,
        region: PanelRegion::Right,
        closable: true,
        owner: PanelOwner::Editor,
        // sinks.rs: Inspector and Assets arms.
        refresh: &[EditorRefreshHint::Inspector, EditorRefreshHint::Assets],
    },
    PanelDescriptor {
        id: ASSETS,
        title: "Assets",
        short_title: "Assets",
        role: PanelRole::Tool,
        region: PanelRegion::Bottom,
        closable: true,
        owner: PanelOwner::Editor,
        // sinks.rs: Assets arm.
        refresh: &[EditorRefreshHint::Assets],
    },
    PanelDescriptor {
        id: LOG,
        title: "Log",
        short_title: "Log",
        role: PanelRole::Tool,
        region: PanelRegion::Bottom,
        closable: true,
        owner: PanelOwner::Editor,
        // sinks.rs: Console arm.
        refresh: &[EditorRefreshHint::Console],
    },
    PanelDescriptor {
        id: DEBUGGER,
        title: "Debugger",
        short_title: "Debug",
        role: PanelRole::Tool,
        region: PanelRegion::Bottom,
        closable: true,
        owner: PanelOwner::Editor,
        // sinks.rs: Console, Project, and Jobs arms.
        refresh: &[
            EditorRefreshHint::Console,
            EditorRefreshHint::Project,
            EditorRefreshHint::Jobs,
        ],
    },
    PanelDescriptor {
        id: PROFILER,
        title: "Profiler",
        short_title: "Prof",
        role: PanelRole::Tool,
        region: PanelRegion::Bottom,
        closable: true,
        owner: PanelOwner::Editor,
        // sinks.rs: no sync_hints arm.
        refresh: &[],
    },
    PanelDescriptor {
        id: TIMELINE,
        title: "Timeline",
        short_title: "Time",
        role: PanelRole::Tool,
        region: PanelRegion::Bottom,
        closable: true,
        owner: PanelOwner::ProjectPackage("acacia-timeline"),
        // sinks.rs: Inspector and Assets arms.
        refresh: &[EditorRefreshHint::Inspector, EditorRefreshHint::Assets],
    },
    PanelDescriptor {
        id: ANIMATION,
        title: "Animation",
        short_title: "Anim",
        role: PanelRole::Tool,
        region: PanelRegion::Bottom,
        closable: true,
        owner: PanelOwner::ProjectPackage("acacia-animation3d"),
        // sinks.rs: Inspector and Assets arms.
        refresh: &[EditorRefreshHint::Inspector, EditorRefreshHint::Assets],
    },
    PanelDescriptor {
        id: BUILD,
        title: "Build",
        short_title: "Build",
        role: PanelRole::Tool,
        region: PanelRegion::Bottom,
        closable: true,
        owner: PanelOwner::ProjectPackage(PLATFORM_BUILD_PACKAGE),
        // sinks.rs: Project arm.
        refresh: &[EditorRefreshHint::Project],
    },
    PanelDescriptor {
        id: TASKS,
        title: "Tasks",
        short_title: "Tasks",
        role: PanelRole::Tool,
        region: PanelRegion::Bottom,
        closable: true,
        owner: PanelOwner::Editor,
        // sinks.rs: Jobs arm.
        refresh: &[EditorRefreshHint::Jobs],
    },
];

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PanelAvailability {
    ids: BTreeSet<String>,
}

impl PanelAvailability {
    pub fn all() -> Self {
        Self {
            ids: PANELS
                .iter()
                .map(|descriptor| descriptor.id.to_string())
                .collect(),
        }
    }

    pub fn for_packages(packages: &ResolvedEnginePackages) -> Self {
        Self {
            ids: PANELS
                .iter()
                .filter(|descriptor| match descriptor.owner {
                    PanelOwner::Editor => true,
                    PanelOwner::ProjectPackage(package) => packages.contains(package),
                })
                .map(|descriptor| descriptor.id.to_string())
                .collect(),
        }
    }

    pub fn contains(&self, id: &str) -> bool {
        self.ids.contains(id)
    }

    pub fn descriptor_ids(&self) -> impl Iterator<Item = &str> {
        self.ids.iter().map(String::as_str)
    }
}

#[derive(Debug, Eq, Error, PartialEq)]
#[error("panel registration mismatch: missing bindings {missing:?}; unknown bindings {unknown:?}")]
pub struct PanelRegistrationError {
    pub missing: Vec<&'static str>,
    pub unknown: Vec<String>,
}

pub fn verify_panel_bindings<I, S>(bound_ids: I) -> Result<(), PanelRegistrationError>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let bound_ids: BTreeSet<String> = bound_ids
        .into_iter()
        .map(|id| id.as_ref().to_owned())
        .collect();
    let missing = PANELS
        .iter()
        .filter(|descriptor| !bound_ids.contains(descriptor.id))
        .map(|descriptor| descriptor.id)
        .collect();
    let unknown = bound_ids
        .iter()
        .filter(|id| descriptor(id).is_none())
        .cloned()
        .collect();
    let error = PanelRegistrationError { missing, unknown };

    if error.missing.is_empty() && error.unknown.is_empty() {
        Ok(())
    } else {
        Err(error)
    }
}

pub fn descriptor(id: &str) -> Option<&'static PanelDescriptor> {
    PANELS.iter().find(|descriptor| descriptor.id == id)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::ffi::OsStr;
    use std::fs;
    use std::path::{Path, PathBuf};

    use super::*;

    const UNKNOWN_PANEL: &str = "unknown-panel";

    fn all_ids() -> BTreeSet<&'static str> {
        PANELS.iter().map(|descriptor| descriptor.id).collect()
    }

    #[test]
    fn complete_panel_binding_set_passes_registration_verification() {
        assert_eq!(verify_panel_bindings(all_ids()), Ok(()));
    }

    #[test]
    fn registration_verification_reports_the_only_missing_panel() {
        let mut bound_ids = all_ids();
        bound_ids.remove(ASSETS);

        let error = verify_panel_bindings(bound_ids).unwrap_err();

        assert_eq!(error.missing, vec![ASSETS]);
        assert!(error.unknown.is_empty());
        assert!(error.to_string().contains(ASSETS));
    }

    #[test]
    fn registration_verification_reports_the_only_unknown_panel() {
        let mut bound_ids = all_ids();
        bound_ids.insert(UNKNOWN_PANEL);

        let error = verify_panel_bindings(bound_ids).unwrap_err();

        assert!(error.missing.is_empty());
        assert_eq!(error.unknown, vec![UNKNOWN_PANEL.to_owned()]);
        assert!(error.to_string().contains(UNKNOWN_PANEL));
    }

    #[test]
    fn panel_registry_has_complete_unique_metadata() {
        assert_eq!(PANELS.len(), 15);
        assert_eq!(all_ids().len(), PANELS.len());

        let non_closable: Vec<&str> = PANELS
            .iter()
            .filter(|descriptor| !descriptor.closable)
            .map(|descriptor| descriptor.id)
            .collect();
        assert_eq!(non_closable, vec![VIEWPORT]);

        for panel in PANELS {
            assert!(!panel.title.is_empty(), "{} has an empty title", panel.id);
            assert!(
                !panel.short_title.is_empty(),
                "{} has an empty short title",
                panel.id
            );
            assert_eq!(descriptor(panel.id), Some(panel));
        }
        assert_eq!(descriptor(UNKNOWN_PANEL), None);
    }

    fn rust_source_paths(root: &Path) -> Vec<PathBuf> {
        fn visit(root: &Path, paths: &mut Vec<PathBuf>) {
            let mut entries: Vec<PathBuf> = fs::read_dir(root)
                .unwrap()
                .map(|entry| entry.unwrap().path())
                .collect();
            entries.sort();

            for path in entries {
                if path.is_dir() {
                    visit(&path, paths);
                } else if path.extension() == Some(OsStr::new("rs")) {
                    paths.push(path);
                }
            }
        }

        let mut paths = Vec::new();
        visit(root, &mut paths);
        paths
    }

    fn raw_string_end(bytes: &[u8], start: usize) -> Option<usize> {
        let mut cursor = start;
        if matches!(bytes.get(cursor), Some(b'b' | b'c')) {
            cursor += 1;
        }
        if bytes.get(cursor) != Some(&b'r') {
            return None;
        }
        cursor += 1;

        let hashes_start = cursor;
        while bytes.get(cursor) == Some(&b'#') {
            cursor += 1;
        }
        if bytes.get(cursor) != Some(&b'"') {
            return None;
        }
        let hashes = cursor - hashes_start;
        cursor += 1;

        while cursor < bytes.len() {
            if bytes[cursor] == b'"' {
                let end = cursor + 1 + hashes;
                if end <= bytes.len() && bytes[cursor + 1..end].iter().all(|byte| *byte == b'#') {
                    return Some(end);
                }
            }
            cursor += 1;
        }

        Some(bytes.len())
    }

    fn quoted_string_end(bytes: &[u8], start: usize) -> usize {
        let mut cursor = start + 1;
        let mut escaped = false;

        while cursor < bytes.len() {
            if escaped {
                escaped = false;
            } else if bytes[cursor] == b'\\' {
                escaped = true;
            } else if bytes[cursor] == b'"' {
                return cursor + 1;
            }
            cursor += 1;
        }

        bytes.len()
    }

    fn character_literal_end(source: &str, start: usize) -> Option<usize> {
        let bytes = source.as_bytes();
        let content = start + 1;
        let after_character = if bytes.get(content) == Some(&b'\\') {
            match bytes.get(content + 1) {
                Some(b'x') => content + 4,
                Some(b'u') => {
                    let closing_brace =
                        bytes[content + 2..].iter().position(|byte| *byte == b'}')?;
                    content + 3 + closing_brace
                }
                Some(_) => content + 2,
                None => return None,
            }
        } else {
            let character = source.get(content..)?.chars().next()?;
            content + character.len_utf8()
        };

        (bytes.get(after_character) == Some(&b'\'')).then_some(after_character + 1)
    }

    fn code_without_comments_or_literals(source: &str) -> String {
        let bytes = source.as_bytes();
        let mut code = Vec::with_capacity(bytes.len());
        let mut index = 0;
        let mut block_depth = 0;

        while index < bytes.len() {
            let next = bytes.get(index + 1).copied();
            if block_depth > 0 {
                if bytes[index] == b'/' && next == Some(b'*') {
                    block_depth += 1;
                    index += 2;
                } else if bytes[index] == b'*' && next == Some(b'/') {
                    block_depth -= 1;
                    index += 2;
                } else {
                    index += 1;
                }
            } else if bytes[index] == b'/' && next == Some(b'/') {
                code.push(b' ');
                while index < bytes.len() && bytes[index] != b'\n' {
                    index += 1;
                }
            } else if bytes[index] == b'/' && next == Some(b'*') {
                code.push(b' ');
                block_depth = 1;
                index += 2;
            } else if let Some(end) = raw_string_end(bytes, index) {
                code.push(b' ');
                index = end;
            } else if bytes[index] == b'\'' {
                if let Some(end) = character_literal_end(source, index) {
                    code.push(b' ');
                    index = end;
                } else {
                    code.push(bytes[index]);
                    index += 1;
                }
            } else if bytes[index] == b'"' {
                code.push(b' ');
                index = quoted_string_end(bytes, index);
            } else {
                code.push(bytes[index]);
                index += 1;
            }
        }

        String::from_utf8(code).unwrap()
    }

    fn contains_identifier(code: &str, target: &str) -> bool {
        code.split(|character: char| !(character == '_' || character.is_alphanumeric()))
            .any(|identifier| identifier == target)
    }

    #[test]
    fn editor_model_sources_are_frontend_neutral() {
        let source_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let forbidden = [
            concat!("sli", "nt"),
            concat!("wi", "nit"),
            concat!("wg", "pu"),
        ];
        let comment_probe = format!("// use {} :: Widget", forbidden[0]);
        let literal_probe = format!("const NAME: &str = \"{}::Widget\";", forbidden[0]);
        let character_probe = format!("let quote = b'\"'; type Probe = {}::Widget;", forbidden[0]);
        let usage_probe = format!("type Probe = {} :: Widget;", forbidden[0]);
        assert!(!contains_identifier(
            &code_without_comments_or_literals(&comment_probe),
            forbidden[0]
        ));
        assert!(!contains_identifier(
            &code_without_comments_or_literals(&literal_probe),
            forbidden[0]
        ));
        assert!(contains_identifier(
            &code_without_comments_or_literals(&character_probe),
            forbidden[0]
        ));
        assert!(contains_identifier(
            &code_without_comments_or_literals(&usage_probe),
            forbidden[0]
        ));
        let mut violations = Vec::new();

        for path in rust_source_paths(&source_root) {
            let source = fs::read_to_string(&path).unwrap();
            let code = code_without_comments_or_literals(&source);
            for identifier in forbidden {
                if contains_identifier(&code, identifier) {
                    violations.push(format!(
                        "{} contains frontend identifier `{identifier}`",
                        path.display()
                    ));
                }
            }
        }

        assert!(
            violations.is_empty(),
            "frontend dependencies found in acacia-editor source:\n{}",
            violations.join("\n")
        );
    }
}
