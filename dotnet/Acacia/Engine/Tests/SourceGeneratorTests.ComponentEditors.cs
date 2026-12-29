using Microsoft.CodeAnalysis;
using Xunit;

namespace Acacia.Engine.Tests;

public partial class SourceGeneratorTests
{
    [Fact]
    public void ComponentEditor_IsDeclaredByItsComponentDescriptorKey()
    {
        const string source = """
            using Acacia.Editor.Inspection;
            using Acacia.Engine;

            namespace Game
            {
                public sealed partial class Turret : AcaciaScript { public int Count; }
                public abstract class SharedEditor<T> : ComponentEditor<T> where T : AcaciaScript { }
                public sealed class TurretEditor : SharedEditor<Turret> { }
            }
            """;

        EditorFixture fixture = RunEditorGenerator(source);

        Assert.Empty(fixture.Errors);
        fixture.Run(declared =>
            Assert.Equal(
                new[] { "componentEditor script://GameAssembly/Game.Turret Game.TurretEditor Game.TurretEditor" },
                declared.Entries
            )
        );
    }

    [Fact]
    public void SecondComponentEditorForOneType_IsCompileError()
    {
        const string source = """
            using Acacia.Editor.Inspection;
            using Acacia.Engine;

            namespace Game
            {
                public sealed partial class Turret : AcaciaScript { public int Count; }
                public sealed class TurretEditor : ComponentEditor<Turret> { }
                public sealed class OtherTurretEditor : ComponentEditor<Turret> { }
            }
            """;

        EditorFixture fixture = RunEditorGenerator(source);

        Diagnostic error = Assert.Single(fixture.Errors, diagnostic => diagnostic.Id == "ACACIA701");
        Assert.Contains("'Game.OtherTurretEditor' and 'Game.TurretEditor' both edit 'Game.Turret'", error.GetMessage());
        Assert.DoesNotContain("EditorDeclarations.g.cs", fixture.GeneratedFiles);
    }

    [Fact]
    public void DescriptorKeyComponentEditor_IsDeclaredWithSupportsMultiEdit()
    {
        const string source = """
            using Acacia.Editor.Inspection;

            namespace Game
            {
                [CustomComponentEditor("acacia.render3d.Camera3D", SupportsMultiEdit = true)]
                public sealed class Camera3DEditor : ComponentEditor { }

                [CustomComponentEditor("script://Rust/game::RustTurret")]
                public sealed class RustTurretEditor : ComponentEditor { }
            }
            """;

        EditorFixture fixture = RunEditorGenerator(source);

        Assert.Empty(fixture.Errors);
        fixture.Run(declared =>
            Assert.Equal(
                new[]
                {
                    "componentEditor acacia.render3d.Camera3D Game.Camera3DEditor Game.Camera3DEditor",
                    "componentEditorMultiEdit acacia.render3d.Camera3D",
                    "componentEditor script://Rust/game::RustTurret Game.RustTurretEditor Game.RustTurretEditor",
                },
                declared.Entries
            )
        );
    }

    [Fact]
    public void InvalidDescriptorKeyComponentEditor_IsCompileError()
    {
        const string source = """
            using Acacia.Editor.Inspection;
            using Acacia.Engine;

            namespace Game
            {
                public sealed partial class Turret : AcaciaScript { public int Count; }

                public sealed class MissingAttributeEditor : ComponentEditor { }

                [CustomComponentEditor("   ")]
                public sealed class BlankKeyEditor : ComponentEditor { }

                [CustomComponentEditor(typeof(Turret))]
                public sealed class WrongConstructorUntypedEditor : ComponentEditor { }

                [CustomComponentEditor("acacia.render3d.Camera3D")]
                public sealed class WrongConstructorTypedEditor : ComponentEditor<Turret> { }

                [CustomComponentEditor("acacia.core.Tag")]
                public sealed class NotAnEditor { }
            }
            """;

        EditorFixture fixture = RunEditorGenerator(source);

        Assert.All(fixture.Errors, diagnostic => Assert.Equal("ACACIA701", diagnostic.Id));
        string[] messages = fixture.Errors.Select(diagnostic => diagnostic.GetMessage()).ToArray();
        Assert.Equal(5, messages.Length);
        Assert.Contains(messages, m => m.Contains("MissingAttributeEditor") && m.Contains("[CustomComponentEditor"));
        Assert.Contains(messages, m => m.Contains("BlankKeyEditor") && m.Contains("non-empty"));
        Assert.Contains(messages, m => m.Contains("WrongConstructorUntypedEditor") && m.Contains("descriptor key"));
        Assert.Contains(messages, m => m.Contains("WrongConstructorTypedEditor") && m.Contains("ComponentEditor<"));
        Assert.Contains(messages, m => m.Contains("NotAnEditor") && m.Contains("ComponentEditor"));
        Assert.DoesNotContain("EditorDeclarations.g.cs", fixture.GeneratedFiles);
    }

    [Fact]
    public void DuplicateDescriptorKeyAcrossTypedAndUntypedEditors_IsCompileError()
    {
        const string source = """
            using Acacia.Editor.Inspection;
            using Acacia.Engine;

            namespace Game
            {
                public sealed partial class Turret : AcaciaScript { public int Count; }
                public sealed class TypedTurretEditor : ComponentEditor<Turret> { }

                [CustomComponentEditor("script://GameAssembly/Game.Turret")]
                public sealed class KeyedTurretEditor : ComponentEditor { }
            }
            """;

        EditorFixture fixture = RunEditorGenerator(source);

        Diagnostic error = Assert.Single(fixture.Errors, diagnostic => diagnostic.Id == "ACACIA701");
        Assert.Contains("'Game.KeyedTurretEditor' and 'Game.TypedTurretEditor' both edit", error.GetMessage());
        Assert.DoesNotContain("EditorDeclarations.g.cs", fixture.GeneratedFiles);
    }

    [Fact]
    public void TypedComponentEditor_SealsUntypedHooksAgainstOverride()
    {
        const string source = """
            using Acacia.Editor;
            using Acacia.Editor.Inspection;
            using Acacia.Engine;
            using Acacia.Engine.Mathematics;

            namespace Game
            {
                public sealed class Turret : AcaciaScript { }

                public sealed class BadTypedEditor : ComponentEditor<Turret>
                {
                    protected override void OnAdded(InspectorTarget target) { }
                    protected override ValidationResult Validate(InspectorTarget target, PropertyPath changed) =>
                        ValidationResult.Ok;
                    protected override void OnChanged(InspectorTarget target, PropertyPath changed) { }
                    protected override Aabb3D? GetFrameBounds(InspectorTarget target) => null;
                }
            }
            """;

        var references = AppDomain
            .CurrentDomain.GetAssemblies()
            .Where(assembly => !assembly.IsDynamic && !string.IsNullOrEmpty(assembly.Location))
            .Select(assembly => MetadataReference.CreateFromFile(assembly.Location))
            .Cast<MetadataReference>()
            .ToList();
        references.Add(
            MetadataReference.CreateFromFile(typeof(global::Acacia.Editor.Inspection.ComponentEditor).Assembly.Location)
        );
        references.Add(MetadataReference.CreateFromFile(typeof(global::Acacia.Engine.AcaciaScript).Assembly.Location));

        var token = TestContext.Current.CancellationToken;
        var compilation = Microsoft.CodeAnalysis.CSharp.CSharpCompilation.Create(
            "SealedHooksCheck",
            new[] { Microsoft.CodeAnalysis.CSharp.CSharpSyntaxTree.ParseText(source, cancellationToken: token) },
            references.DistinctBy(reference => reference.Display),
            new Microsoft.CodeAnalysis.CSharp.CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary)
        );
        var errors = compilation
            .GetDiagnostics(token)
            .Where(diagnostic => diagnostic.Severity == DiagnosticSeverity.Error)
            .ToArray();

        Assert.Equal(4, errors.Count(diagnostic => diagnostic.Id == "CS0239"));
    }
}
