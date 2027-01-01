using Xunit;

namespace Acacia.Engine.Tests;

public partial class SourceGeneratorTests
{
    [Theory]
    [InlineData(true)]
    [InlineData(false)]
    public void EditorTools_BuiltinIconRequiresTheEngineAssembly(bool engine)
    {
        const string source = """
            using Acacia.Editor.Authoring;
            [EditorTool("acacia.shape", Icon = "builtin:shape-edit")]
            public sealed class ShapeTool : EditorTool { }
            """;
        EditorFixture fixture = RunEditorGenerator(source, engine);
        if (engine)
        {
            Assert.Empty(fixture.Errors);
            Assert.Contains("EditorDeclarations.g.cs", fixture.GeneratedFiles);
        }
        else
        {
            Assert.Contains(fixture.Errors, diagnostic =>
                diagnostic.Id == "ACACIA701" && diagnostic.GetMessage().Contains("assets/")
            );
        }
    }

    [Fact]
    public void EditorTools_AreListedById_WithTheirDescriptorAndFactory()
    {
        const string source = """
            using Acacia.Editor.Authoring;
            using Acacia.Engine.Rendering3D;

            namespace Studio
            {
                [EditorTool(
                    "studio.paint",
                    DisplayName = "Paint",
                    Icon = "assets/icons/paint.png",
                    ComponentTarget = typeof(Camera3D),
                    Order = 5,
                    Dimensions = EditorTargetDimensions.D3)]
                public sealed class PaintTool : EditorTool { }

                public static class Nested
                {
                    [EditorTool("studio.measure", Icon = "assets/icons/measure.png")]
                    internal sealed class MeasureTool : EditorTool
                    {
                        internal MeasureTool() { }
                    }
                }

                public abstract class ToolBase : EditorTool { }

                public sealed class UndeclaredTool : ToolBase { }
            }
            """;

        EditorFixture fixture = RunEditorGenerator(source);

        Assert.Empty(fixture.Errors);
        fixture.Run(declared =>
            Assert.Equal(
                new[]
                {
                    "tool studio.measure|MeasureTool|All|assets/icons/measure.png|0|none Studio.Nested+MeasureTool",
                    "tool studio.paint|Paint|D3|assets/icons/paint.png|5|acacia.render3d.Camera3D Studio.PaintTool",
                },
                declared.Entries
            )
        );
    }

    [Fact]
    public void InvalidEditorTools_AreCompileErrors()
    {
        const string source = """
            using Acacia.Editor.Authoring;
            using Acacia.Engine;

            [EditorTool("select", Icon = "assets/icons/a.png")] public sealed class Builtin : EditorTool { }
            [EditorTool("universal", Icon = "assets/icons/a.png")] public sealed class BuiltinUniversal : EditorTool { }
            [EditorTool("rect", Icon = "assets/icons/a.png")] public sealed class BuiltinRect : EditorTool { }
            [EditorTool(" ", Icon = "assets/icons/a.png")] public sealed class Blank : EditorTool { }
            [EditorTool("studio.abstract", Icon = "assets/icons/a.png")] public abstract class Abstract : EditorTool { }
            [EditorTool("studio.plain", Icon = "assets/icons/a.png")] public sealed class NotATool { }
            [EditorTool("studio.no-icon")] public sealed class NoIcon : EditorTool { }
            [EditorTool("studio.icon", Icon = "Assets/Icons/Paint.png")] public sealed class BadIcon : EditorTool { }
            [EditorTool("studio.target", Icon = "assets/icons/a.png", ComponentTarget = typeof(Component3D))]
            public sealed class AbstractTarget : EditorTool { }
            [EditorTool("studio.name", DisplayName = "", Icon = "assets/icons/a.png")]
            public sealed class NoName : EditorTool { }
            [EditorTool("studio.dimensions", Icon = "assets/icons/a.png", Dimensions = EditorTargetDimensions.None)]
            public sealed class NoDimensions : EditorTool { }
            [EditorTool("studio.ctor", Icon = "assets/icons/a.png")]
            public sealed class NeedsArgs : EditorTool { public NeedsArgs(int value) { } }
            [EditorTool("studio.generic", Icon = "assets/icons/a.png")] public sealed class Generic<T> : EditorTool { }
            [EditorTool("studio.same", Icon = "assets/icons/a.png")] public sealed class First : EditorTool { }
            [EditorTool("studio.same", Icon = "assets/icons/b.png")] public sealed class Second : EditorTool { }
            """;

        EditorFixture fixture = RunEditorGenerator(source);

        string[] messages = fixture
            .Errors.Where(diagnostic => diagnostic.Id == "ACACIA701")
            .Select(diagnostic => diagnostic.GetMessage())
            .ToArray();
        Assert.Equal(14, messages.Length);
        Assert.Contains(messages, message =>
            message.Contains("[EditorTool] on 'Builtin': tool id 'select' is a built-in tool id.")
        );
        Assert.Contains(messages, message =>
            message.Contains("[EditorTool] on 'BuiltinUniversal': tool id 'universal' is a built-in tool id.")
        );
        Assert.Contains(messages, message =>
            message.Contains("[EditorTool] on 'BuiltinRect': tool id 'rect' is a built-in tool id.")
        );
        Assert.Contains(messages, message =>
            message.Contains("[EditorTool] on 'Blank': the tool id must not be empty.")
        );
        Assert.Contains(messages, message =>
            message.Contains("[EditorTool] on 'Abstract': the class must not be abstract.")
        );
        Assert.Contains(messages, message =>
            message.Contains(
                "[EditorTool] on 'NotATool': the class must derive from Acacia.Editor.Authoring.EditorTool."
            )
        );
        Assert.Contains(messages, message => message.Contains("[EditorTool] on 'NoIcon': the tool needs an Icon"));
        Assert.Contains(messages, message =>
            message.Contains(
                "[EditorTool] on 'BadIcon': icon 'Assets/Icons/Paint.png' is not a project asset path: it must start "
                    + "with assets/."
            )
        );
        Assert.Contains(messages, message =>
            message.Contains(
                "[EditorTool] on 'AbstractTarget': component target 'Acacia.Engine.Component3D' must be a component "
                    + "class that is not abstract."
            )
        );
        Assert.Contains(messages, message =>
            message.Contains("[EditorTool] on 'NoName': the tool's DisplayName must not be empty.")
        );
        Assert.Contains(messages, message =>
            message.Contains("[EditorTool] on 'NoDimensions': the tool dimensions must name General, D2 or D3.")
        );
        Assert.Contains(messages, message =>
            message.Contains("[EditorTool] on 'NeedsArgs': the class must have a parameterless constructor")
        );
        Assert.Contains(messages, message =>
            message.Contains("[EditorTool] on 'Generic<T>': the class must not be generic")
        );
        Assert.Contains(messages, message =>
            message.Contains("editor tool id 'studio.same' is already declared in this assembly.")
        );
    }
}
