use super::*;

#[test]
fn initializing_open_reuses_restored_window_before_enable() {
    assert_initialization_restore(Initialization::Declared);
}

#[test]
fn loaded_open_is_restored_before_enable_without_replacing_its_reference() {
    assert_initialization_restore(Initialization::Loaded);
}

#[test]
fn runtime_registered_windows_restore_before_initializing_open() {
    assert_initialization_restore(Initialization::Runtime);
}

#[test]
fn closing_a_restored_window_during_initialization_does_not_reopen_it() {
    assert_initialization_restore(Initialization::Close);
}

enum Initialization {
    Declared,
    Loaded,
    Runtime,
    Close,
}

fn assert_initialization_restore(kind: Initialization) {
    let _lock = MANAGED_TEST_LOCK
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let fixture = tempfile::tempdir().unwrap();
    let marker = fixture.path().join("initialization.txt");
    let source = r#"
using Acacia.Editor;
using Acacia.Editor.Windows;
[EditorWindow("initialization")]
public sealed class Window : EditorWindow {
    public int Value = 1;
    private static Window? cached;
    private static void Log(string message) => System.IO.File.AppendAllText(MARKER, message + "\n");
    public override void OnEnable() => Log("enable:" + Value);
    LOADED_HOOK
    [OnCodeInitializing] private static void Initialize() {
        RUNTIME_REGISTRATION
        Log("initializing");
        var window = EditorWindows.Open<Window>();
        cached ??= window;
        Log($"initialized:{window.Value}:{ReferenceEquals(window, cached)}");
        CLOSE_WINDOW
    }
    [MenuItem("Tests/Set")] public static void SetValue() => EditorWindows.Open<Window>().Value = 42;
}
"#.replace("MARKER", &serde_json::to_string(marker.to_str().unwrap()).unwrap())
        .replace("[EditorWindow(\"initialization\")]", if matches!(kind, Initialization::Runtime) { "" } else { "[EditorWindow(\"initialization\")]" })
        .replace("RUNTIME_REGISTRATION", if matches!(kind, Initialization::Runtime) {
            "EditorWindowRegistry.Register(new EditorWindowDescriptor(\"initialization\", \"Window\", \"Tests\", DockArea.Right), () => new Window());"
        } else { "" })
        .replace("CLOSE_WINDOW", if matches!(kind, Initialization::Close) { "window.Close();" } else { "" })
        .replace("LOADED_HOOK", if matches!(kind, Initialization::Loaded) {
            "[OnCodeLoaded] private static void Loaded() => cached = EditorWindows.Open<Window>();"
        } else { "" });
    let assembly = build_fixture_assembly(&managed_editor_dir(), fixture.path(), &source);
    let services = super::windows::window_services();
    let install = || {
        let document = CoreClrDeclarationProducer
            .startup_declarations(Some(&assembly), None, &[], &|_| Ok(()))
            .unwrap();
        services
            .install_extensions(LoadedEditorDeclarations::from_provider(
                document,
                ExtensionProvider::CoreClr,
            ))
            .unwrap();
    };
    install();
    services
        .execute_extension_command("menu:Tests/Set")
        .unwrap();
    write(&marker, "");
    install();
    let expected = if matches!(kind, Initialization::Close) {
        assert!(crate::managed_editor::open_windows().unwrap().is_empty());
        "initializing\ninitialized:42:True\n"
    } else {
        "initializing\ninitialized:42:True\nenable:42\n"
    };
    assert_eq!(std::fs::read_to_string(&marker).unwrap(), expected);
    services.shutdown_with_host();
}
