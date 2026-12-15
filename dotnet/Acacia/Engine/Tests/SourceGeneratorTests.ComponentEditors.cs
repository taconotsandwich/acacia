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
}
