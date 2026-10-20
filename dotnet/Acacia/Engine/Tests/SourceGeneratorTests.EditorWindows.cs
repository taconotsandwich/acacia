using Xunit;

namespace Acacia.Engine.Tests;

public partial class SourceGeneratorTests
{
    [Fact]
    public void EditorWindowAttribute_DeclaresTheWindowWithoutRunningItsConstructor()
    {
        EditorFixture fixture = RunEditorGenerator("""
            using Acacia.Editor;
            using Acacia.Editor.Windows;

            [EditorWindow("acme.palette", Title = "Palette", Category = "Tools", Dock = DockArea.Left, Instances = EditorWindowInstances.Multiple)]
            public sealed class Palette : EditorWindow
            {
                public Palette() => throw new System.Exception("declaration must not construct");
            }

            [EditorWindow("acme.notes")]
            public class Notes : EditorWindow { }

            public sealed class RuntimeNotes : Notes { }
            """);

        Assert.Empty(fixture.Errors);
        fixture.Run(declared => Assert.Equal(new[]
        {
            "window Notes creatable []",
            "declared acme.notes|Notes|General|Right|Single",
            "window Palette creatable []",
            "declared acme.palette|Palette|Tools|Left|Multiple",
            "window RuntimeNotes creatable []",
        }, declared.Entries));
    }

    [Fact]
    public void InvalidEditorWindowAttribute_IsCompileError()
    {
        EditorFixture fixture = RunEditorGenerator("""
            using Acacia.Editor;
            using Acacia.Editor.Windows;

            [EditorWindow("invalid.base")] public sealed class NotAWindow { }
            [EditorWindow("invalid.abstract")] public abstract class AbstractWindow : EditorWindow { }
            [EditorWindow("invalid.ctor")] public sealed class NeedsArgument : EditorWindow { public NeedsArgument(int value) { } }
            [EditorWindow(" ")] public sealed class Blank : EditorWindow { }
            [EditorWindow("same")] public sealed class First : EditorWindow { }
            [EditorWindow("same")] public sealed class Second : EditorWindow { }
            [EditorWindow("invalid.dock", Dock = (DockArea)99)] public sealed class BadDock : EditorWindow { }
            [EditorWindow("invalid.instances", Instances = (EditorWindowInstances)99)] public sealed class BadInstances : EditorWindow { }
            """);

        Assert.Equal(7, fixture.Errors.Count(error => error.Id == "ACACIA701"));
    }
}
