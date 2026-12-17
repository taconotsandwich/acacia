use super::*;
use acacia_paths::install::{Bundle, INSTALL_IDENTITY_FILE};
use acacia_process_supervisor::ProcessRunErrorKind;
use std::time::Duration;

const WORKSPACE: &str = "/engine";
const AUDIO: &str = "ACACIA_ENGINE_PACKAGE_FILTERED;ACACIA_ENGINE_PACKAGE_ACACIA_AUDIO";
const UI: &str = "ACACIA_ENGINE_PACKAGE_FILTERED;ACACIA_ENGINE_PACKAGE_ACACIA_UI";

const WHOLE: EngineBuildSettings<'static> = WHOLE_ENGINE;

fn root(settings: EngineBuildSettings<'_>) -> PathBuf {
    settings.output_root(Path::new(WORKSPACE))
}

fn with_defines(package_defines: &str) -> EngineBuildSettings<'_> {
    EngineBuildSettings {
        package_defines,
        ..WHOLE
    }
}

fn flavours() -> [EngineBuildSettings<'static>; 7] {
    [
        WHOLE,
        EngineBuildSettings { editor: false, ..WHOLE },
        EngineBuildSettings { browser: true, ..WHOLE },
        EngineBuildSettings {
            native_aot: true,
            ..WHOLE
        },
        EngineBuildSettings {
            editor: false,
            browser: true,
            ..WHOLE
        },
        EngineBuildSettings {
            editor: false,
            native_aot: true,
            ..WHOLE
        },
        EngineBuildSettings {
            browser: true,
            native_aot: true,
            ..WHOLE
        },
    ]
}

#[test]
fn only_the_plain_editor_build_of_the_whole_engine_owns_the_unkeyed_root() {
    let whole = Path::new(WORKSPACE).join("target/dotnet");
    for defines in ["", ";", " ; "] {
        assert_eq!(root(with_defines(defines)), whole, "`{defines}`");
    }
    for settings in flavours().into_iter().skip(1) {
        assert_ne!(root(settings), whole, "{settings:?}");
        assert!(
            root(settings).starts_with(whole.join("filtered")),
            "{settings:?}: {}",
            root(settings).display()
        );
    }
    for settings in flavours() {
        let selected = EngineBuildSettings {
            package_defines: AUDIO,
            ..settings
        };
        assert!(root(selected).starts_with(whole.join("filtered")), "{selected:?}");
    }
}

#[test]
fn a_keyed_root_is_sixteen_hex_digits() {
    let selection = root(with_defines(AUDIO));
    let key = selection
        .strip_prefix(Path::new(WORKSPACE).join("target/dotnet/filtered"))
        .unwrap();
    let key = key.to_str().unwrap();
    assert_eq!(key.len(), 16);
    assert!(
        key.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f')),
        "{key}"
    );
}

#[test]
fn the_key_names_the_set_of_defines_for_every_flavour() {
    for flavour in flavours() {
        let expected = root(EngineBuildSettings {
            package_defines: "A;B;C",
            ..flavour
        });
        for same in ["C;B;A", "B;A;C;A", "A;;B; C ;", "A;B;C;C;C"] {
            let settings = EngineBuildSettings {
                package_defines: same,
                ..flavour
            };
            assert_eq!(root(settings), expected, "`{same}` {flavour:?}");
        }
    }
}

#[test]
fn settings_that_compile_different_engines_have_different_roots() {
    let mut roots = Vec::new();
    for defines in ["", AUDIO, UI, "A", "A;B", "AB", "A;B;C"] {
        for flavour in flavours() {
            roots.push((
                root(EngineBuildSettings {
                    package_defines: defines,
                    ..flavour
                }),
                format!("`{defines}` {flavour:?}"),
            ));
        }
    }
    for (index, (left, left_settings)) in roots.iter().enumerate() {
        for (right, right_settings) in &roots[index + 1..] {
            assert_ne!(left, right, "{left_settings} and {right_settings}");
        }
    }
}

#[test]
fn the_arguments_hold_every_setting_and_the_root() {
    let whole_root = root(WHOLE);
    assert_eq!(
        WHOLE.msbuild_arguments(&whole_root),
        [
            "-p:AcaciaEditor=true",
            "-p:AcaciaDotnetOutputRoot=/engine/target/dotnet"
        ]
    );

    let browser = EngineBuildSettings {
        package_defines: "A;B",
        editor: false,
        browser: true,
        native_aot: false,
    };
    assert_eq!(
        browser.msbuild_arguments(Path::new("/r")),
        [
            "-p:AcaciaEnginePackageDefines=A%3BB",
            "-p:AcaciaEditor=false",
            "-p:AcaciaBrowser=true",
            "-p:AcaciaDotnetOutputRoot=/r",
        ]
    );

    let native_aot = EngineBuildSettings {
        package_defines: "",
        editor: false,
        browser: false,
        native_aot: true,
    };
    assert_eq!(
        native_aot.msbuild_arguments(Path::new("/r")),
        [
            "-p:AcaciaEditor=false",
            "-p:AcaciaNativeAot=true",
            "-p:AcaciaUsePrebuiltSourceGenerator=true",
            "-p:AcaciaDotnetOutputRoot=/r",
        ]
    );
    assert_eq!(
        native_aot.flavour_arguments(),
        [
            "-p:AcaciaEditor=false",
            "-p:AcaciaNativeAot=true",
            "-p:AcaciaUsePrebuiltSourceGenerator=true",
        ]
    );
}

#[test]
fn a_property_argument_escapes_what_msbuild_reads_as_syntax() {
    assert_eq!(msbuild_property_arg("Name", "plain"), "-p:Name=plain");
    assert_eq!(msbuild_property_arg("Name", "a;b"), "-p:Name=a%3Bb");
    assert_eq!(msbuild_property_arg("Name", "100%"), "-p:Name=100%25");
    assert_eq!(msbuild_property_arg("Name", "%3B;"), "-p:Name=%253B%3B");
    assert_eq!(
        msbuild_property_arg("AcaciaDotnetOutputRoot", "/odd;dir/100%"),
        "-p:AcaciaDotnetOutputRoot=/odd%3Bdir/100%25"
    );
}

fn soon() -> Option<Instant> {
    Some(Instant::now() + Duration::from_millis(150))
}

#[test]
fn a_root_has_one_holder_at_a_time() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path().join("target/dotnet/filtered/key");
    let held = lock_engine_output_root(&root, None, &|| false).unwrap();
    assert!(root.join(".lock").is_file());

    let Err(DotnetOutputError::Process(waiting)) = lock_engine_output_root(&root, soon(), &|| false) else {
        panic!("a second holder took a held root");
    };
    assert_eq!(waiting.kind, ProcessRunErrorKind::Deadline);

    drop(held);
    lock_engine_output_root(&root, soon(), &|| false).unwrap();
}

#[test]
fn a_waiting_build_gives_up_when_canceled() {
    let directory = tempfile::tempdir().unwrap();
    let _held = lock_engine_output_root(directory.path(), None, &|| false).unwrap();
    let Err(DotnetOutputError::Process(waiting)) = lock_engine_output_root(directory.path(), None, &|| true) else {
        panic!("a canceled wait took a held root");
    };
    assert_eq!(waiting.kind, ProcessRunErrorKind::Canceled);
}

#[test]
fn different_roots_do_not_wait_for_each_other() {
    let directory = tempfile::tempdir().unwrap();
    let first = lock_engine_output_root(&directory.path().join("a"), None, &|| false).unwrap();
    let second = lock_engine_output_root(&directory.path().join("b"), soon(), &|| false).unwrap();
    drop((first, second));
}

#[test]
fn a_root_that_cannot_be_made_names_the_root() {
    let directory = tempfile::tempdir().unwrap();
    let file = directory.path().join("file");
    std::fs::write(&file, b"").unwrap();
    let Err(DotnetOutputError::IO { root, .. }) = lock_engine_output_root(&file.join("root"), None, &|| false) else {
        panic!("a root below a file was made");
    };
    assert_eq!(root, file.join("root"));
}

struct InstalledBundle {
    _directory: tempfile::TempDir,
    bundle: Bundle,
    cache: PathBuf,
}

impl InstalledBundle {
    fn with_stamp(stamp: &str) -> Self {
        let directory = tempfile::tempdir().unwrap();
        let prefix = directory.path().join("install");
        let bundle = Bundle::prefix(prefix);
        std::fs::create_dir_all(bundle.resources_dir()).unwrap();
        let installed = Self {
            cache: directory.path().join("cache"),
            _directory: directory,
            bundle,
        };
        installed.write_stamp(stamp);
        installed
    }

    fn write_stamp(&self, stamp: &str) {
        std::fs::write(self.bundle.resources_dir().join(INSTALL_IDENTITY_FILE), stamp).unwrap();
    }

    fn root(&self, settings: EngineBuildSettings<'_>, workspace: &Path) -> PathBuf {
        settings.output_root_with(workspace, Some((&self.bundle, &self.cache)))
    }
}

#[test]
fn an_install_writes_under_the_user_cache() {
    let install = InstalledBundle::with_stamp("{\"commit\":\"a\"}");
    let whole = install.root(WHOLE, Path::new(WORKSPACE));
    assert!(
        whole.starts_with(install.cache.join("engine-builds")),
        "{}",
        whole.display()
    );
    assert_eq!(whole.file_name().unwrap(), "dotnet");
    assert!(!whole.starts_with(WORKSPACE));
    let keyed = install.root(with_defines(AUDIO), Path::new(WORKSPACE));
    assert_eq!(keyed.parent().unwrap().parent().unwrap(), whole);
    assert_ne!(install.root(with_defines(UI), Path::new(WORKSPACE)), keyed);
}

#[test]
fn an_installed_root_is_keyed_by_the_source_root_and_the_stamp() {
    let install = InstalledBundle::with_stamp("one");
    let first = install.root(WHOLE, Path::new("/engine"));
    assert_eq!(install.root(WHOLE, Path::new("/engine")), first);
    assert_ne!(install.root(WHOLE, Path::new("/other")), first);
    install.write_stamp("two");
    assert_ne!(install.root(WHOLE, Path::new("/engine")), first);
}

#[test]
fn an_installed_root_names_the_source_root_by_its_canonical_path() {
    let install = InstalledBundle::with_stamp("one");
    let source = install._directory.path().join("source");
    std::fs::create_dir_all(source.join("inner")).unwrap();
    let through_parent = source.join("inner").join("..");
    assert_eq!(install.root(WHOLE, &source), install.root(WHOLE, &through_parent));
}

#[test]
fn a_checkout_keeps_its_target_root() {
    assert_eq!(
        WHOLE.output_root_with(Path::new(WORKSPACE), None),
        Path::new(WORKSPACE).join("target/dotnet")
    );
}
