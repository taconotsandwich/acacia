using Acacia.Editor.Windows;
using Xunit;

namespace Acacia.Editor.Tests;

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
        EditorCommands.Register(new CommandDescriptor("test.chord", "Test", "Tests", ""), _ => { });

        EditorCommands.RegisterShortcut(new ShortcutBinding("test.chord", chord));

        Assert.Equal(chord, Assert.Single(EditorCommands.GetRegisteredShortcuts()).Shortcut);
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
        EditorCommands.Register(new CommandDescriptor("test.chord", "Test", "Tests", ""), _ => { });

        Assert.Throws<ArgumentException>(() =>
            EditorCommands.RegisterShortcut(new ShortcutBinding("test.chord", chord))
        );
        Assert.Empty(EditorCommands.GetRegisteredShortcuts());
    }

    private sealed class NoTransport : IEditorHostTransport
    {
        public string Dispatch(string requestJson) => throw new InvalidOperationException(requestJson);
    }
}
