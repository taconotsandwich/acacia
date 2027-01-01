using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;
using Xunit;

namespace Acacia.Engine.Tests;

public partial class SourceGeneratorTests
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
    public void ValidShortcutChord_EmitsDeclarations(string chord)
    {
        string literal = SymbolDisplay.FormatLiteral(chord, true);
        EditorFixture fixture = RunEditorGenerator(
            $$"""
            using Acacia.Editor;
            using Acacia.Editor.Windows;
            public static class Tools
            {
                [Shortcut("tools.next", {{literal}})]
                public static void Next() { }
            }
            """
        );

        Assert.Empty(fixture.Errors);
        Assert.Contains("EditorDeclarations.g.cs", fixture.GeneratedFiles);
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
    public void InvalidShortcutChord_IsCompileError(string chord)
    {
        string source = $$"""
            using Acacia.Editor;
            using Acacia.Editor.Windows;
            public static class Tools
            {
                [MenuItem("Tools/Bake", Shortcut = "{{chord}}")]
                public static void Bake() { }
                [Shortcut("tools.next", "{{chord}}")]
                public static void Next() { }
            }
            """;

        EditorFixture fixture = RunEditorGenerator(source);

        Assert.Equal(2, fixture.Errors.Count(diagnostic => diagnostic.Id == "ACACIA701"));
        Assert.All(fixture.Errors, diagnostic => Assert.Equal(DiagnosticSeverity.Error, diagnostic.Severity));
        Assert.DoesNotContain("EditorDeclarations.g.cs", fixture.GeneratedFiles);
    }
}
