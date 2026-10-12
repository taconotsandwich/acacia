use super::*;

// Integration test targets that keep their own binary. Every other libtest
// integration target of a package is a module of its one `integration` binary.
const SEPARATE_BINARIES: &[(&str, &str)] = &[
    // Linux x86_64 only; net_impairment re-executes itself with `--exact`
    // inside a user and network namespace.
    ("acacia-cli", "backend_conformance"),
    ("acacia-cli", "net_impairment"),
    // CoreCLR libtest hosts: each starts the runtime once per process.
    ("acacia-editor-runtime", "input_injection"),
    ("acacia-editor-runtime", "runtime_api_probe"),
    ("acacia-editor-runtime", "scripted_play"),
    // Holds its staged payload paths as process state.
    ("acacia-editor-runtime", "editor_play_native_payload"),
    // Holds a per-binary lock: concurrent wgpu instances crash the Vulkan
    // loader.
    ("acacia-editor-runtime", "render_frame"),
    // Deferred opt-in GUI probe (deferred_targets.tsv).
    ("acacia-editor-shell", "normal_close"),
    // Blocks managed-play service starts for the whole process.
    ("acacia-net", "managed_play_admission"),
    // Each starts CoreCLR once per process with its own runtimeconfig;
    // dotnet_hosting also sets DOTNET_ROOT.
    ("acacia-script-cs", "dotnet_hosting"),
    ("acacia-script-cs", "script_lifecycle"),
    // Each binary has its own linkme script registry, and data_only names
    // `data_only::OnlyData`.
    ("acacia-script-rs", "behavior_plugin"),
    ("acacia-script-rs", "data_only"),
    ("acacia-script-rs", "plugin"),
    // The backend registry is built once per process, and the two need
    // opposite install orders.
    ("acacia-video", "installed_backends"),
    ("acacia-video", "late_backend_install"),
];

#[test]
fn each_package_builds_at_most_one_libtest_integration_binary() {
    let inventory =
        CargoInventory::workspace(&crate::workspace_root().unwrap()).expect("live inventory");
    let mut separate = BTreeSet::new();
    let mut crowded = Vec::new();
    for (package, metadata) in &inventory.packages {
        let mut merged = Vec::new();
        for target in &metadata.targets {
            if target.kind != InventoryKind::IntegrationTest
                || !target.tested_by_default
                || !target.uses_libtest_harness
            {
                continue;
            }
            let entry = (package.as_str(), target.name.as_str());
            if SEPARATE_BINARIES.contains(&entry) {
                separate.insert(entry);
            } else {
                merged.push(entry.1);
            }
        }
        if merged.len() > 1 {
            crowded.push(format!("{package}: {}", merged.join(", ")));
        }
    }
    assert!(
        crowded.is_empty(),
        "packages with more than one libtest integration binary; make each a module of \
         tests/integration/main.rs, or list a target that needs its own process in \
         SEPARATE_BINARIES with the reason:\n{}",
        crowded.join("\n")
    );
    let stale = SEPARATE_BINARIES
        .iter()
        .filter(|entry| !separate.contains(*entry))
        .collect::<Vec<_>>();
    assert!(
        stale.is_empty(),
        "SEPARATE_BINARIES names targets that are not tested libtest integration targets: \
         {stale:?}"
    );
}

#[test]
fn unit_tests_are_modules_under_src_tests() {
    let root = crate::workspace_root().unwrap();
    let files = crate::git_source_files::enumerate(
        &root,
        ["--", "crates/*/src/*"],
        "list crate sources",
        "crate source path is not UTF-8",
        |command| command.output(),
        Some,
    )
    .unwrap();
    let mut violations = Vec::new();
    for relative in &files {
        let Some((crate_dir, inside)) = split_crate_source(relative) else {
            continue;
        };
        if nests_tests_folder(inside) {
            violations.push(format!("{relative}: a tests/ folder inside src/tests/"));
        }
        if !relative.ends_with(".rs") || !root.join(relative).is_file() {
            continue;
        }
        let source = std::fs::read_to_string(root.join(relative)).unwrap();
        if !source.contains("include!") && !source.contains("#[path") {
            continue;
        }
        let syntax = syn::parse_file(&source).unwrap_or_else(|error| panic!("{relative}: {error}"));
        let mut wiring = SourceWiring::default();
        syn::visit::Visit::visit_file(&mut wiring, &syntax);
        let directory = Path::new(relative).parent().unwrap();
        let in_src_tests = inside.starts_with("tests/");
        for (spliced, literal) in wiring.paths {
            let resolved = normalize(&directory.join(&literal));
            let form = if spliced {
                format!("include!(\"{literal}\")")
            } else {
                format!("#[path = \"{literal}\"]")
            };
            if resolved.starts_with(Path::new(crate_dir).join("tests")) {
                violations.push(format!(
                    "{relative}: {form} compiles the integration test file {} into the library",
                    resolved.display()
                ));
            } else if resolved.starts_with(Path::new(crate_dir).join("src/tests")) {
                if spliced && !in_src_tests {
                    violations.push(format!(
                        "{relative}: {form} splices unit tests; declare them as a \
                         #[cfg(test)] #[path] module instead"
                    ));
                }
            } else if spliced && holds_tests(&root.join(&resolved)) {
                violations.push(format!(
                    "{relative}: {form} splices the test module file {} from outside \
                     src/tests; move it under src/tests as a #[cfg(test)] #[path] module",
                    resolved.display()
                ));
            }
        }
    }
    assert!(violations.is_empty(), "{}", violations.join("\n"));
}

// `crates/<name>/src/<inside>` as `("crates/<name>", "<inside>")`.
fn split_crate_source(relative: &str) -> Option<(&str, &str)> {
    let rest = relative.strip_prefix("crates/")?;
    let (name, inside) = rest.split_once("/src/")?;
    (!name.contains('/')).then(|| (&relative[..("crates/".len() + name.len())], inside))
}

fn nests_tests_folder(inside: &str) -> bool {
    let mut folders = inside.split('/').rev().skip(1).collect::<Vec<_>>();
    folders.reverse();
    folders.first() == Some(&"tests") && folders[1..].contains(&"tests")
}

fn normalize(path: &Path) -> PathBuf {
    let mut normalized = PathBuf::new();
    for component in path.components() {
        match component {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                normalized.pop();
            }
            _ => normalized.push(component.as_os_str()),
        }
    }
    normalized
}

// Whether a spliced file defines a test function or a module compiled only
// under `cfg(test)`.
fn holds_tests(path: &Path) -> bool {
    let Ok(source) = std::fs::read_to_string(path) else {
        return false;
    };
    let syntax =
        syn::parse_file(&source).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    let mut tests = TestItems::default();
    syn::visit::Visit::visit_file(&mut tests, &syntax);
    tests.found
}

#[derive(Default)]
struct TestItems {
    found: bool,
}

impl<'ast> syn::visit::Visit<'ast> for TestItems {
    fn visit_item_fn(&mut self, item: &'ast syn::ItemFn) {
        self.found |= item.attrs.iter().any(|attribute| {
            attribute.path().segments.last().is_some_and(|segment| {
                segment.ident == "test" || segment.ident.to_string().ends_with("_test")
            })
        });
        syn::visit::visit_item_fn(self, item);
    }

    fn visit_item_mod(&mut self, item: &'ast syn::ItemMod) {
        self.found |= item.content.is_some()
            && item.attrs.iter().any(|attribute| {
                attribute.path().is_ident("cfg")
                    && attribute
                        .parse_args::<syn::Meta>()
                        .is_ok_and(|meta| requires_test(&meta))
            });
        syn::visit::visit_item_mod(self, item);
    }
}

// Whether a cfg predicate holds only under `cfg(test)`.
fn requires_test(meta: &syn::Meta) -> bool {
    match meta {
        syn::Meta::Path(path) => path.is_ident("test"),
        syn::Meta::List(list) => {
            let Ok(nested) = list.parse_args_with(
                syn::punctuated::Punctuated::<syn::Meta, syn::Token![,]>::parse_terminated,
            ) else {
                return false;
            };
            if list.path.is_ident("all") {
                nested.iter().any(requires_test)
            } else if list.path.is_ident("any") {
                !nested.is_empty() && nested.iter().all(requires_test)
            } else {
                false
            }
        }
        syn::Meta::NameValue(_) => false,
    }
}

// Every `include!` literal (true) and `#[path]` literal (false) in a file.
// Both resolve from the file's folder; a `#[path]` inside an inline module
// would resolve below it, which no crate does.
#[derive(Default)]
struct SourceWiring {
    paths: Vec<(bool, String)>,
}

impl<'ast> syn::visit::Visit<'ast> for SourceWiring {
    fn visit_macro(&mut self, mac: &'ast syn::Macro) {
        if mac.path.is_ident("include") {
            if let Ok(literal) = mac.parse_body::<syn::LitStr>() {
                self.paths.push((true, literal.value()));
            }
        }
        syn::visit::visit_macro(self, mac);
    }

    fn visit_item_mod(&mut self, item: &'ast syn::ItemMod) {
        for attribute in &item.attrs {
            if !attribute.path().is_ident("path") {
                continue;
            }
            if let syn::Meta::NameValue(syn::MetaNameValue {
                value:
                    syn::Expr::Lit(syn::ExprLit {
                        lit: syn::Lit::Str(literal),
                        ..
                    }),
                ..
            }) = &attribute.meta
            {
                self.paths.push((false, literal.value()));
            }
        }
        syn::visit::visit_item_mod(self, item);
    }
}
