using Acacia.Editor.Windows;
using Xunit;

namespace Acacia.Editor.Tests;

[Collection(EditorReportsCollection.Name)]
public sealed class EditorShortcutChordTests
{
    [Theory]
    [InlineData("shift+cmd+b")]
    [InlineData(" Option + Left ")]
    [InlineData("F00012")]
    [InlineData("Ctrl+1")]
    [InlineData("Ctrl+ /")]
    [InlineData("Ctrl+BracketLeft")]
    [InlineData("Ctrl+]")]
    [InlineData("Alt+Equal")]
    [InlineData("Shift+`")]
    [InlineData("Backslash")]
    public void Runtime_registration_accepts_native_chord_spellings(string chord)
    {
        using var bridge = EditorApi.InstallBridge(
            new EditorHostBridge(new NativeEditorHost(new NoTransport(), () => { }))
        );
        EditorCommandRegistry.Register(new CommandDescriptor("test.chord", "Test", "Tests", ""), _ => { });

        EditorCommandRegistry.RegisterShortcut(new ShortcutBinding("test.chord", chord));

        Assert.Equal(chord, Assert.Single(EditorCommandRegistry.GetAllShortcuts()).Shortcut);
    }

    [Fact]
    public void Runtime_registration_allows_one_command_across_multiple_window_contexts()
    {
        using var bridge = EditorApi.InstallBridge(
            new EditorHostBridge(new NativeEditorHost(new NoTransport(), () => { }))
        );
        EditorCommandRegistry.Register(new CommandDescriptor("test.multi", "Test", "Tests", ""), _ => { });

        EditorCommandRegistry.RegisterShortcut(new ShortcutBinding("test.multi", "Ctrl+K", "win.first"));
        EditorCommandRegistry.RegisterShortcut(new ShortcutBinding("test.multi", "Ctrl+K", "win.second"));

        var registered = EditorCommandRegistry.GetAllShortcuts();
        Assert.Equal(2, registered.Count);
        Assert.Contains(new ShortcutBinding("test.multi", "Ctrl+K", "win.first"), registered);
        Assert.Contains(new ShortcutBinding("test.multi", "Ctrl+K", "win.second"), registered);

        Assert.Throws<ArgumentException>(() =>
            EditorCommandRegistry.RegisterShortcut(new ShortcutBinding("test.multi", "Ctrl+L", "win.first"))
        );
    }

    [Fact]
    public void Window_type_shortcut_binds_to_every_registered_window_id_without_error()
    {
        using var reports = new EditorReportCapture();
        using var session = EditorPluginBootstrap.CreateStartupSessionForTesting([
            typeof(DeclaredMenuRoots).Assembly.Location,
        ]);

        Assert.Empty(reports.Errors);
        Assert.Contains(
            new ShortcutDeclaration(DeclaredMenuRoots.DualShortcutId, "F10", DeclaredMenuRoots.DualWindowFirstId),
            session.Declarations.Shortcuts
        );
        Assert.Contains(
            new ShortcutDeclaration(DeclaredMenuRoots.DualShortcutId, "F10", DeclaredMenuRoots.DualWindowSecondId),
            session.Declarations.Shortcuts
        );
    }

    [Theory]
    [InlineData("Ctrl+")]
    [InlineData("Ctrl++B")]
    [InlineData("Hyper+B")]
    [InlineData("Ctrl+Cmd+B")]
    [InlineData("Ctrl+F13")]
    [InlineData("Ctrl+BB")]
    [InlineData("Alpha1")]
    [InlineData("Ctrl+LeftBracket")]
    [InlineData("Alt+Equals")]
    [InlineData("é")]
    public void Runtime_registration_refuses_invalid_chords(string chord)
    {
        using var bridge = EditorApi.InstallBridge(
            new EditorHostBridge(new NativeEditorHost(new NoTransport(), () => { }))
        );
        EditorCommandRegistry.Register(new CommandDescriptor("test.chord", "Test", "Tests", ""), _ => { });

        Assert.Throws<ArgumentException>(() =>
            EditorCommandRegistry.RegisterShortcut(new ShortcutBinding("test.chord", chord))
        );
        Assert.Empty(EditorCommandRegistry.GetAllShortcuts());
    }

    private sealed class NoTransport : IEditorHostTransport
    {
        public string Dispatch(string requestJson) => throw new InvalidOperationException(requestJson);
    }
}
