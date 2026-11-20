use std::{
    collections::BTreeMap,
    path::{Component, Path, PathBuf},
};

use super::source_scope;

// The module paths each file a crate root reaches is declared at: its module
// path under the root, after the root's own path-derived module. A file no
// root reaches keeps its path-derived module.
pub(super) type DeclaredModules = BTreeMap<PathBuf, Vec<Vec<String>>>;

pub(super) fn source_modules(
    path: &Path,
    default_module: &[String],
    overrides: &DeclaredModules,
) -> Vec<Vec<String>> {
    overrides
        .get(path)
        .cloned()
        .unwrap_or_else(|| vec![default_module.to_vec()])
}

// Places every file `roots` reach the way rustc does, through the walk the
// test-layout guard runs. Wiring the walk cannot place is an error.
pub(super) fn declared_modules(
    roots: &[PathBuf],
    read: impl Fn(&Path) -> Option<String> + Sync,
) -> Result<DeclaredModules, String> {
    let tree = acacia_dev_catalog::source_modules::walk(roots, read);
    if !tree.errors.is_empty() {
        return Err(tree.errors.into_iter().collect::<Vec<_>>().join("\n"));
    }
    let mut modules = DeclaredModules::new();
    for placement in tree.placements {
        let (_, mut module) = source_scope(&placement.root);
        module.extend(placement.module);
        let declared = modules.entry(placement.file).or_default();
        if !declared.contains(&module) {
            declared.push(module);
        }
    }
    Ok(modules)
}

// The crate roots Cargo infers among `paths`: each `src/lib.rs` and
// `src/main.rs`, and each file directly in a `tests` folder outside `src`.
pub(super) fn conventional_roots<'a>(paths: impl IntoIterator<Item = &'a Path>) -> Vec<PathBuf> {
    paths
        .into_iter()
        .filter(|path| {
            let folder = path.parent().and_then(Path::file_name);
            let name = path.file_name().and_then(|name| name.to_str());
            if folder.is_some_and(|folder| folder == "src") {
                matches!(name, Some("lib.rs" | "main.rs"))
            } else {
                folder.is_some_and(|folder| folder == "tests")
                    && path.extension().is_some_and(|extension| extension == "rs")
                    && !path.components().any(|part| part.as_os_str() == "src")
            }
        })
        .map(Path::to_path_buf)
        .collect()
}

pub(super) fn normalized_path(path: PathBuf) -> PathBuf {
    let mut normalized = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                normalized.pop();
            }
            _ => normalized.push(component.as_os_str()),
        }
    }
    normalized
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use super::{DeclaredModules, conventional_roots, declared_modules, source_modules};
    use crate::source_text_ratchet::source_scope;

    #[test]
    fn redirects_descendant_modules_from_the_declared_module() {
        let overrides = modules_of(&[
            (
                "crates/example/src/lib.rs",
                r#"#[path = "tests/a/mod.rs"]
mod a;"#,
            ),
            ("crates/example/src/tests/a/mod.rs", "mod b;"),
            ("crates/example/src/tests/a/b.rs", ""),
        ]);
        let modules = modules_at("crates/example/src/tests/a/b.rs", &overrides);

        assert_eq!(modules, vec![module(&["a", "b"])]);
        assert!(!modules.contains(&module(&["tests", "a", "b"])));
    }

    #[test]
    fn redirects_descendants_through_three_external_modules() {
        let overrides = modules_of(&[
            (
                "crates/example/src/lib.rs",
                r#"#[path = "tests/a/mod.rs"]
mod a;"#,
            ),
            ("crates/example/src/tests/a/mod.rs", "mod b;"),
            ("crates/example/src/tests/a/b.rs", "mod c;"),
            ("crates/example/src/tests/a/b/c.rs", ""),
        ]);

        assert_eq!(
            modules_at("crates/example/src/tests/a/b/c.rs", &overrides),
            vec![module(&["a", "b", "c"])]
        );
    }

    #[test]
    fn redirects_included_files_from_the_declared_module() {
        let overrides = modules_of(&[
            (
                "crates/example/src/lib.rs",
                r#"#[path = "tests/backend/mod.rs"]
mod backend;"#,
            ),
            (
                "crates/example/src/tests/backend/mod.rs",
                r#"mod tests {
    include!("core.rs");
}"#,
            ),
            ("crates/example/src/tests/backend/core.rs", ""),
        ]);

        assert_eq!(
            modules_at("crates/example/src/tests/backend/core.rs", &overrides),
            vec![module(&["backend", "tests"])]
        );
    }

    #[test]
    fn keeps_path_derived_module_without_an_override() {
        let overrides = modules_of(&[("crates/example/src/plain/nested.rs", "")]);

        assert_eq!(
            modules_at("crates/example/src/plain/nested.rs", &overrides),
            vec![module(&["plain", "nested"])]
        );
    }

    #[test]
    fn keeps_every_module_that_splices_the_same_file() {
        let overrides = modules_of(&[
            (
                "crates/example/src/lib.rs",
                r#"#[path = "shared.rs"]
mod first;

#[path = "shared.rs"]
mod second;"#,
            ),
            ("crates/example/src/shared.rs", ""),
        ]);

        assert_eq!(
            modules_at("crates/example/src/shared.rs", &overrides),
            vec![module(&["first"]), module(&["second"])]
        );
    }

    fn modules_of(sources: &[(&str, &str)]) -> DeclaredModules {
        let sources = sources
            .iter()
            .map(|(path, source)| (PathBuf::from(path), (*source).to_string()))
            .collect::<std::collections::BTreeMap<_, _>>();
        let roots = conventional_roots(sources.keys().map(PathBuf::as_path));
        declared_modules(&roots, |path| sources.get(path).cloned())
            .expect("place synthetic Rust sources")
    }

    fn modules_at(path: &str, overrides: &DeclaredModules) -> Vec<Vec<String>> {
        let path = Path::new(path);
        let (_, default_module) = source_scope(path);
        source_modules(path, &default_module, overrides)
    }

    fn module(segments: &[&str]) -> Vec<String> {
        segments
            .iter()
            .map(|segment| (*segment).to_string())
            .collect()
    }
}
