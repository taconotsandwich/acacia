using Xunit;

namespace Acacia.Engine.Tests;

public partial class SourceGeneratorTests
{
    [Fact]
    public void WindowUpdates_RecordInheritedOverridesAndPrivateRuntimeTypesOnly()
    {
        EditorFixture fixture = RunEditorGenerator(
            """
            using Acacia.Editor.Windows;

            public abstract class UpdatingBase : EditorWindow
            {
                protected override void OnUpdate() { }
            }
            public sealed class Inherited : UpdatingBase { }
            public sealed class Generic<T> : UpdatingBase { }
            public sealed class Quiet : EditorWindow { }
            public abstract class HidingBase : EditorWindow
            {
                protected new virtual void OnUpdate() { }
            }
            public sealed class Hiding : HidingBase
            {
                protected override void OnUpdate() { }
            }
            public sealed class Updating : EditorWindow
            {
                protected override void OnUpdate() { }
            }
            public static class Runtime
            {
                private sealed class Hidden : UpdatingBase { }
            }
            """
        );

        Assert.Empty(fixture.Errors);
        fixture.Run(declared =>
            Assert.Equal(
                new[] { "updates Generic`1", "updates Inherited", "updates Runtime+Hidden", "updates Updating" },
                declared.Entries.Where(entry => entry.StartsWith("updates ", StringComparison.Ordinal))
            )
        );
    }

    [Fact]
    public void EditorWindowAttribute_DeclaresTheWindowWithoutRunningItsConstructor()
    {
        EditorFixture fixture = RunEditorGenerator(
            """
            using Acacia.Editor;
            using Acacia.Editor.Windows;

            [EditorWindow(
                "acme.palette",
                DisplayName = "Palette",
                Category = "Tools",
                Dock = DockArea.Left,
                Instances = EditorWindowInstances.Multiple)]
            public sealed class Palette : EditorWindow
            {
                public Palette() => throw new System.Exception("declaration must not construct");
            }

            [EditorWindow("acme.notes")]
            public class Notes : EditorWindow { }

            public sealed class RuntimeNotes : Notes { }
            """
        );

        Assert.Empty(fixture.Errors);
        fixture.Run(declared =>
            Assert.Equal(
                new[]
                {
                    "window Notes creatable",
                    "declared acme.notes|Notes|General|Right|Single",
                    "window Palette creatable",
                    "declared acme.palette|Palette|Tools|Left|Multiple",
                    "window RuntimeNotes creatable",
                },
                declared.Entries
            )
        );
    }

    [Fact]
    public void EditorWindowAttribute_DeclaresTheAssetsItOpens()
    {
        EditorFixture fixture = RunEditorGenerator(
            """
            using Acacia.Editor;
            using Acacia.Editor.Windows;

            [EditorWindow("acme.palette", Opens = new[] { "PaletteData|acaciadata|2", "SwatchData|swatch|-1" })]
            public sealed class Palette : EditorWindow { }
            """
        );

        Assert.Empty(fixture.Errors);
        fixture.Run(declared =>
            Assert.Equal(
                new[]
                {
                    "window Palette creatable",
                    "declared acme.palette|Palette|General|Right|Single",
                    "opens acme.palette|PaletteData|acaciadata|2",
                    "opens acme.palette|SwatchData|swatch|-1",
                },
                declared.Entries
            )
        );
    }

    [Theory]
    [InlineData("PaletteData|acaciadata")]
    [InlineData("PaletteData|acaciadata|2|extra")]
    [InlineData(" |acaciadata|2")]
    [InlineData("PaletteData||2")]
    [InlineData("PaletteData|.acaciadata|2")]
    [InlineData("PaletteData|acacia/data|2")]
    [InlineData("PaletteData|acaciadata|first")]
    public void InvalidEditorWindowOpens_IsCompileError(string entry)
    {
        EditorFixture fixture = RunEditorGenerator(
            $$"""
            using Acacia.Editor;
            using Acacia.Editor.Windows;

            [EditorWindow("acme.palette", Opens = new[] { "{{entry}}" })]
            public sealed class Palette : EditorWindow { }
            """
        );

        Assert.Single(fixture.Errors, error => error.Id == "ACACIA701" && error.GetMessage().Contains("Opens entry"));
    }

    [Fact]
    public void InvalidEditorWindowAttribute_IsCompileError()
    {
        EditorFixture fixture = RunEditorGenerator(
            """
            using Acacia.Editor;
            using Acacia.Editor.Windows;

            [EditorWindow("invalid.base")] public sealed class NotAWindow { }
            [EditorWindow("invalid.abstract")] public abstract class AbstractWindow : EditorWindow { }
            [EditorWindow("invalid.ctor")]
            public sealed class NeedsArgument : EditorWindow { public NeedsArgument(int value) { } }
            [EditorWindow(" ")] public sealed class Blank : EditorWindow { }
            [EditorWindow("same")] public sealed class First : EditorWindow { }
            [EditorWindow("same")] public sealed class Second : EditorWindow { }
            [EditorWindow("invalid.dock", Dock = (DockArea)99)] public sealed class BadDock : EditorWindow { }
            [EditorWindow("invalid.instances", Instances = (EditorWindowInstances)99)]
            public sealed class BadInstances : EditorWindow { }
            """
        );

        Assert.Equal(7, fixture.Errors.Count(error => error.Id == "ACACIA701"));
    }
}
