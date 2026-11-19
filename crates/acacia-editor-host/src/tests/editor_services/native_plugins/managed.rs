use super::*;
use crate::managed_editor::fixture::{
    FIXTURE_ASSEMBLY, MANAGED_TEST_LOCK, dotnet_build, fixture_project, managed_editor_dir, write,
};
use crate::managed_editor::{
    CoreClrDeclarationProducer, DeclarationProducer, load_project_startup_declarations,
};

/// Editor code with plain imports of the fixture plugin, in an assembly with no
/// scripts. Its unload and load hooks note what they could reach.
fn editor_code(marker: &Path, generation: &str) -> String {
    let marker = serde_json::to_string(marker.to_str().unwrap()).unwrap();
    format!(
        r#"
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using Acacia.Editor;
using Acacia.Engine;

public static partial class ImportFixture {{
    [LibraryImport("sample")]
    [UnmanagedCallConv(CallConvs = new[] {{ typeof(CallConvCdecl) }})]
    private static partial int native_editor_plugin_value();

    [LibraryImport("sample")]
    [UnmanagedCallConv(CallConvs = new[] {{ typeof(CallConvCdecl) }})]
    private static partial int native_editor_plugin_fail();

    private static void Note(string stage) {{
        string reached;
        try {{
            reached = native_editor_plugin_value().ToString();
            native_editor_plugin_fail();
            reached += " " + PluginError.GetLastError("sample");
        }} catch (DllNotFoundException) {{
            reached = "not found";
        }}
        System.IO.File.AppendAllText({marker}, "{generation} " + stage + ": " + reached + "\n");
    }}

    [OnCodeLoaded]
    private static void Loaded() => Note("loaded");

    [OnCodeUnloading]
    private static void Unloading() => Note("unloading");
}}
"#
    )
}

#[test]
fn editor_csharp_imports_the_plugins_running_for_it() {
    let _managed = MANAGED_TEST_LOCK
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let fixture = Fixture::new();
    let (project, services) = fixture.project();
    publish(&project, &fixture.generation("first"));

    let code = fixture.directory.path().join("code");
    std::fs::create_dir_all(&code).unwrap();
    let csproj = code.join("fixture.csproj");
    let source = code.join("ImportFixture.cs");
    let marker = code.join("reached.txt");
    write(
        &csproj,
        &fixture_project(&managed_editor_dir()).replace(
            "<Nullable>",
            "<AllowUnsafeBlocks>true</AllowUnsafeBlocks>\n    <Nullable>",
        ),
    );
    let assembly = code.join(format!("bin/Debug/net10.0/{FIXTURE_ASSEMBLY}.dll"));
    let build = |generation: &str| {
        write(&source, &editor_code(&marker, generation));
        dotnet_build(&csproj, &code, &[]);
    };
    let reload = || {
        let _host = services.extension_scope();
        load_project_startup_declarations(
            &project,
            Some(&CoreClrDeclarationProducer),
            Some(&assembly),
            None,
            &Default::default(),
            &|| services.retire_rust_editor_for_reload(),
            &|| services.replace_native_plugins(),
        )
        .unwrap();
    };
    let reached = || -> Vec<String> {
        let text = std::fs::read_to_string(&marker).unwrap();
        std::fs::remove_file(&marker).unwrap();
        text.lines().map(str::to_owned).collect()
    };

    build("first");
    reload();
    assert_eq!(fixture.events(), ["load"]);
    assert_eq!(reached(), ["first loaded: 7 native-editor-plugin failed"]);

    build("second");
    publish(&project, &fixture.generation("second"));
    reload();
    assert_eq!(fixture.events(), ["unload", "load"]);
    assert_eq!(
        reached(),
        [
            "first unloading: 7 native-editor-plugin failed",
            "second loaded: 7 native-editor-plugin failed",
        ]
    );

    // New code cannot reach a plugin that refused to run, and is told so plainly.
    build("third");
    publish(&project, &fixture.generation("third"));
    REFUSE.store(true, Ordering::Relaxed);
    reload();
    REFUSE.store(false, Ordering::Relaxed);
    assert_eq!(fixture.events(), ["unload"]);
    assert_eq!(
        reached(),
        [
            "second unloading: 7 native-editor-plugin failed",
            "third loaded: not found",
        ]
    );
    assert_eq!(native_plugin_console(&services).len(), 1);

    CoreClrDeclarationProducer
        .startup_declarations(None, None, &[], &|_| Ok(()))
        .unwrap();
    services.stop_native_plugins();
    fixture.reports();
}
