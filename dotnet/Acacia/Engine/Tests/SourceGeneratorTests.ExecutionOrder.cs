using System.Text;
using Acacia.SourceGenerator;
using Xunit;

namespace Acacia.Engine.Tests;

public partial class SourceGeneratorTests
{
    [Theory]
    [InlineData(false)]
    [InlineData(true)]
    public void ExecutionOrder_InheritsTheNearestBaseAndHonorsExplicitOverrides(bool editorTypes)
    {
        EditorFixture fixture = RunEditorGenerator(
            """
            using Acacia.Engine;
            using Acacia.Editor;
            using Acacia.Editor.Build;

            namespace Game
            {
                [ExecutionOrder(-20)] public abstract class RootScript : AcaciaScript { }
                [ExecutionOrder(-10)] public abstract class NearScript : RootScript { }
                public sealed class GrandScript : RootScript { }
                public sealed class InheritedScript : NearScript { }
                [ExecutionOrder(0)] public sealed class ZeroScript : NearScript { }
                [ExecutionOrder(7)] public sealed class OwnScript : NearScript { }
            }
            namespace Tools
            {
                [ExecutionOrder(-20)] public abstract class RootProcessor : BuildProcessor { }
                [ExecutionOrder(-10)] public abstract class NearProcessor : RootProcessor { }
                public sealed class GrandProcessor : RootProcessor { }
                public sealed class InheritedProcessor : NearProcessor { }
                [ExecutionOrder(0)] public sealed class ZeroProcessor : NearProcessor { }
                [ExecutionOrder(7)] public sealed class OwnProcessor : NearProcessor { }

                [ExecutionOrder(-20)] public abstract class RootHooks { }
                [ExecutionOrder(-10)] public abstract class NearHooks : RootHooks { }
                public sealed class Hooks : NearHooks
                {
                    [OnCodeInitializing] public static void FromBase() { }
                    [OnCodeInitializing, ExecutionOrder(3)] public static void Explicit() { }
                }
            }
            """
        );
        Assert.Empty(fixture.Errors);
        if (editorTypes)
        {
            fixture.Run(declared =>
            {
                Assert.Equal(
                    new[]
                    {
                        "buildProcessor Tools.GrandProcessor -20",
                        "buildProcessor Tools.InheritedProcessor -10",
                        "buildProcessor Tools.ZeroProcessor 0",
                        "buildProcessor Tools.OwnProcessor 7",
                    },
                    declared.Entries.Where(entry => entry.StartsWith("buildProcessor ", StringComparison.Ordinal))
                );
                Assert.Equal(
                    new[]
                    {
                        "hook CodeInitializing Tools.Hooks FromBase -10",
                        "hook CodeInitializing Tools.Hooks Explicit 3",
                    },
                    declared.Entries.Where(entry => entry.StartsWith("hook ", StringComparison.Ordinal))
                );
            });
        }
        else
        {
            string registration = Assert
                .Single(fixture.Output.SyntaxTrees, tree =>
                    tree.FilePath.EndsWith("ScriptRegistration.g.cs", StringComparison.Ordinal)
                )
                .GetText(TestContext.Current.CancellationToken)
                .ToString();
            foreach (
                var (name, order) in new[]
                {
                    ("Game.GrandScript", -20),
                    ("Game.InheritedScript", -10),
                    ("Game.ZeroScript", 0),
                    ("Game.OwnScript", 7),
                }
            )
            {
                ulong id = XxHash64.Hash(Encoding.UTF8.GetBytes(name));
                string prefix = $"SetScriptExecutionOrder(0x{id:X16}UL";
                if (order == 0)
                    Assert.DoesNotContain(prefix, registration, StringComparison.Ordinal);
                else
                    Assert.Contains($"{prefix}, {order});", registration, StringComparison.Ordinal);
            }
        }
    }
}
