use super::*;
use source_modules::TestKind;

// Integration test targets that keep their own binary. Every other libtest
// integration target of a package is a module of its one `integration` binary.
const SEPARATE_BINARIES: &[(&str, &str)] = &[
    // Device fixtures mutate process-wide driver and server state.
    ("acacia-audio", "asio_driver"),
    ("acacia-audio", "asio_runtime"),
    ("acacia-audio", "jack_driver"),
    ("acacia-audio", "jack_failures"),
    ("acacia-audio", "jack_runtime"),
    ("acacia-audio", "pipewire_driver"),
    ("acacia-audio", "pipewire_runtime"),
    ("acacia-audio", "pulseaudio_driver"),
    ("acacia-audio", "pulseaudio_runtime"),
    // CoreCLR libtest hosts: each starts the runtime once per process.
    ("acacia-audio-ffi", "managed_audio_processors"),
    ("acacia-behavior-ffi", "script_lifecycle"),
    // Its global allocator counts for the whole process.
    ("acacia-benchmark-support", "process_allocations"),
    // Linux x86_64 only; net_impairment re-executes itself with `--exact`
    // inside a user and network namespace.
    ("acacia-cli", "backend_conformance"),
    ("acacia-cli", "net_impairment"),
    // Builds the editor registry, which a process builds once, with the
    // audio or editor shell script's panels where `integration` builds it
    // with the 2D and 3D rendering editors.
    ("acacia-editor-app", "audio_editor"),
    ("acacia-editor-app", "editor_ui"),
    // CoreCLR libtest hosts: each starts the runtime once per process.
    ("acacia-editor-runtime", "scripted_play"),
    // Holds its staged payload paths as process state.
    ("acacia-editor-runtime", "editor_play_native_payload"),
    // Its scene names the script by `module_path!()`, which matches the
    // `#[script]` component name (crate name and ident) only at a crate root.
    ("acacia-editor-runtime", "native_live_fields"),
    // Installs its stub presenter in the editor registry, which a process
    // builds once.
    ("acacia-editor-runtime", "presenter_linked"),
    // Native RPC fixtures pin crate-root script names and their linked
    // method registry through CARGO_CRATE_NAME (Player, RpcOnly, Motion).
    ("acacia-net", "native_script_rpc"),
    // CoreCLR libtest hosts: each starts the runtime once per process.
    ("acacia-net-ffi", "clr_replication"),
    // Blocks managed-play service starts for the whole process.
    ("acacia-net-ffi", "managed_play_admission"),
    // CoreCLR libtest hosts: each starts the runtime once per process.
    ("acacia-physics3d-ffi", "rigidbody_lookup"),
    // Each starts CoreCLR once per process with its own runtimeconfig.
    ("acacia-script-cs", "dotnet_hosting"),
    // Uses only the test host's export retention so engine export lists cannot mask missing managed callbacks.
    ("acacia-script-cs", "managed_exports"),
    ("acacia-script-cs", "script_lifecycle"),
    // Each binary has its own linkme script registry, and data_only names
    // `data_only::OnlyData`.
    ("acacia-script-rs", "behavior_plugin"),
    ("acacia-script-rs", "data_only"),
    ("acacia-script-rs", "plugin"),
    // CoreCLR libtest hosts: each starts the runtime once per process.
    ("acacia-terrain3d-ffi", "terrain_scripting"),
    // Each counting global allocator must observe only its own test binary.
    ("acacia-tween", "admission_storage"),
    ("acacia-tween", "allocations"),
    ("acacia-tween", "camera_allocations"),
    ("acacia-tween", "hierarchy_reprovisioning"),
    ("acacia-tween", "material_targets"),
    ("acacia-tween", "outputs"),
    ("acacia-tween", "performance"),
    ("acacia-tween", "scale"),
    ("acacia-tween", "ui_image_targets"),
    ("acacia-tween", "ui_targets"),
    // CoreCLR libtest host: starts the runtime once per process.
    ("acacia-ui-ffi", "ui_presentation"),
    // The backend registry is built once per process, and the two need
    // opposite install orders.
    ("acacia-video", "installed_backends"),
    ("acacia-video", "late_backend_install"),
];

#[test]
fn each_package_builds_at_most_one_libtest_integration_binary() {
    let inventory = CargoInventory::workspace(&acacia_dev_support::workspace_root().unwrap()).expect("live inventory");
    let mut separate = BTreeSet::new();
    let mut crowded = Vec::new();
    let mut misnamed = Vec::new();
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
        match merged.as_slice() {
            [] | ["integration"] => {}
            [name] => misnamed.push(format!("{package}: {name}")),
            _ => crowded.push(format!("{package}: {}", merged.join(", "))),
        }
    }
    assert!(
        crowded.is_empty(),
        "packages with more than one libtest integration binary; make each a module of \
         tests/integration/main.rs, or list a target that needs its own process in \
         SEPARATE_BINARIES with the reason:\n{}",
        crowded.join("\n")
    );
    assert!(
        misnamed.is_empty(),
        "libtest integration binaries not named `integration`; move the target to \
         tests/integration/main.rs and name it `integration`, or list a target that \
         needs its own process in SEPARATE_BINARIES with the reason:\n{}",
        misnamed.join("\n")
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
    let root = acacia_dev_support::workspace_root().unwrap();
    let files = acacia_dev_support::git_source_files::enumerate(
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
        if split_crate_source(relative).is_some_and(|(_, inside)| nests_tests_folder(inside)) {
            violations.push(format!("{relative}: a tests/ folder inside src/tests/"));
        }
    }
    let mut roots = source_modules::workspace_roots(&root).unwrap();
    // Fixture packages outside the workspace wire their own files too.
    let fixture_roots = files
        .iter()
        .map(PathBuf::from)
        .filter(|path| !roots.contains(path) && is_default_package_root(&root, path))
        .collect::<Vec<_>>();
    roots.extend(fixture_roots);
    let tree = source_modules::walk(&roots, |path| std::fs::read_to_string(root.join(path)).ok());
    violations.extend(tree.errors);
    for wiring in &tree.wiring {
        let relative = wiring.file.to_str().unwrap();
        let Some((crate_dir, inside)) = split_crate_source(relative) else {
            continue;
        };
        let (literal, resolved) = (&wiring.literal, &wiring.resolved);
        let form = if wiring.spliced {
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
            if wiring.spliced && !inside.starts_with("tests/") {
                violations.push(format!(
                    "{relative}: {form} splices unit tests; declare them as a \
                     #[cfg(test)] #[path] module instead"
                ));
            }
        } else if wiring.spliced && holds_tests(&root.join(resolved)) {
            violations.push(format!(
                "{relative}: {form} splices the test module file {} from outside \
                 src/tests; move it under src/tests as a #[cfg(test)] #[path] module",
                resolved.display()
            ));
        }
    }
    for site in &tree.tests {
        let relative = site.file.to_str().unwrap();
        let Some((_, inside)) = split_crate_source(relative) else {
            continue;
        };
        let path = &site.path;
        match &site.kind {
            TestKind::FileModule(resolved) if !in_src_tests(resolved) => violations.push(format!(
                "{relative}: #[cfg(test)] mod {path} loads {} from outside src/tests; \
                 move it under src/tests as a #[cfg(test)] #[path] module",
                resolved.display()
            )),
            TestKind::FileModule(_) => {}
            _ if inside.starts_with("tests/") => {}
            TestKind::InlineModule => violations.push(format!(
                "{relative}: #[cfg(test)] module `{path}` has its body outside src/tests; \
                 move it under src/tests as a #[cfg(test)] #[path] module"
            )),
            TestKind::Function => violations.push(format!(
                "{relative}: test function `{path}` is outside src/tests; move it under \
                 src/tests as part of a #[cfg(test)] #[path] module"
            )),
            TestKind::Macro => violations.push(format!(
                "{relative}: macro `{path}` carries a test attribute or a test-only cfg \
                 outside src/tests, which only its expansion places; move it under src/tests"
            )),
        }
    }
    // Wiring in a source no target's module tree loads goes unchecked.
    for relative in &files {
        let path = Path::new(relative);
        if split_crate_source(relative).is_none()
            || path.extension().is_none_or(|extension| extension != "rs")
            || tree.reached.contains(path)
        {
            continue;
        }
        let source = std::fs::read_to_string(root.join(path)).unwrap_or_default();
        if source.contains("include!") || source.contains("#[path") {
            violations.push(format!(
                "{relative}: no target's module tree loads it, so its include! and \
                 #[path] wiring goes unchecked"
            ));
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

// Whether `path` is the `src/lib.rs` or `src/main.rs` beside a package's
// `Cargo.toml`, a root Cargo picks without a target table naming it.
fn is_default_package_root(root: &Path, path: &Path) -> bool {
    let Some(package) = path.parent().and_then(Path::parent) else {
        return false;
    };
    (path.ends_with("src/lib.rs") || path.ends_with("src/main.rs")) && root.join(package).join("Cargo.toml").is_file()
}

// Whether a file lies under some crate's `src/tests/`.
fn in_src_tests(path: &Path) -> bool {
    path.to_str()
        .and_then(split_crate_source)
        .is_some_and(|(_, inside)| inside.starts_with("tests/"))
}

fn nests_tests_folder(inside: &str) -> bool {
    let mut folders = inside.split('/').rev().skip(1).collect::<Vec<_>>();
    folders.reverse();
    folders.first() == Some(&"tests") && folders[1..].contains(&"tests")
}

// Whether a spliced file defines a test function or a module compiled only
// under `cfg(test)`, or holds a macro that carries either.
fn holds_tests(path: &Path) -> bool {
    let Ok(source) = std::fs::read_to_string(path) else {
        return false;
    };
    // An expression splice holds no items.
    let Ok(syntax) = syn::parse_file(&source) else {
        return false;
    };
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
        self.found |= item.attrs.iter().any(source_modules::is_test_attribute);
        syn::visit::visit_item_fn(self, item);
    }

    fn visit_item_mod(&mut self, item: &'ast syn::ItemMod) {
        self.found |= item.content.is_some() && item.attrs.iter().any(source_modules::requires_test);
        syn::visit::visit_item_mod(self, item);
    }

    fn visit_macro(&mut self, mac: &'ast syn::Macro) {
        self.found |= source_modules::carries_test(mac);
    }
}
