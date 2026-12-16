using Xunit;

namespace Acacia.Engine.Tests;

public partial class SourceGeneratorTests
{
    [Fact]
    public void BuildProcessorSubclasses_AreListedInExecutionOrder()
    {
        // Found by base class, nested and indirect ones too, abstract ones
        // left out: [ExecutionOrder] on the class, then type full name.
        const string source = """
            using Acacia.Editor.Build;
            using Acacia.Engine;

            namespace Studio
            {
                public abstract class Shared : BuildProcessor { }

                public sealed class Stamp : Shared
                {
                    public static int Created;
                    public Stamp() { Created++; }
                }

                [ExecutionOrder(-5)]
                internal sealed class Clean : BuildProcessor { }

                public sealed class Archive : BuildProcessor { }

                public static class Outer
                {
                    [ExecutionOrder(5)]
                    public sealed class Upload : BuildProcessor { }
                }
            }
            """;

        EditorFixture fixture = RunEditorGenerator(source);

        Assert.Empty(fixture.Errors);
        fixture.Run(declared =>
        {
            Assert.Equal(
                new[]
                {
                    "buildProcessor Studio.Clean -5",
                    "buildProcessor Studio.Archive 0",
                    "buildProcessor Studio.Stamp 0",
                    "buildProcessor Studio.Outer+Upload 5",
                },
                declared.Entries
            );

            // Each factory makes a new processor of its own type.
            foreach (Action create in declared.Runs)
                create();
            Assert.Equal(1, declared.StaticField("Studio.Stamp", "Created"));
        });
    }

    [Fact]
    public void AssetPostprocessorSubclasses_AreListedInExecutionOrder()
    {
        // Listed beside the build processors, in their own order; a class
        // that is both is listed as both.
        const string source = """
            using Acacia.Editor.Assets;
            using Acacia.Editor.Build;
            using Acacia.Engine;

            namespace Studio
            {
                public abstract class Shared : AssetPostprocessor { }

                public sealed class Thumbnails : Shared
                {
                    public static int Created;
                    public Thumbnails() { Created++; }
                }

                [ExecutionOrder(-1)]
                public sealed class Atlas : AssetPostprocessor { }

                [ExecutionOrder(3)]
                public sealed class Stamp : BuildProcessor { }
            }
            """;

        EditorFixture fixture = RunEditorGenerator(source);

        Assert.Empty(fixture.Errors);
        fixture.Run(declared =>
        {
            Assert.Equal(
                new[]
                {
                    "buildProcessor Studio.Stamp 3",
                    "assetPostprocessor Studio.Atlas -1",
                    "assetPostprocessor Studio.Thumbnails 0",
                },
                declared.Entries
            );

            foreach (Action create in declared.Runs)
                create();
            Assert.Equal(1, declared.StaticField("Studio.Thumbnails", "Created"));
        });
    }

    [Fact]
    public void AssetPostprocessorTheEditorCannotCreate_IsCompileError()
    {
        const string source = """
            using Acacia.Editor.Assets;

            namespace Studio
            {
                public sealed class NeedsName : AssetPostprocessor
                {
                    public NeedsName(string name) { }
                }
            }
            """;

        EditorFixture fixture = RunEditorGenerator(source);

        Assert.Equal(
            new[]
            {
                "AssetPostprocessor 'Studio.NeedsName' must be a non-generic type its assembly can reach, "
                    + "with a parameterless constructor it can call, so the editor can create it.",
            },
            fixture
                .Errors.Where(diagnostic => diagnostic.Id == "ACACIA701")
                .Select(diagnostic => diagnostic.GetMessage())
        );
        Assert.DoesNotContain("EditorDeclarations.g.cs", fixture.GeneratedFiles);
    }

    [Fact]
    public void BuildProcessorTheEditorCannotCreate_IsCompileError()
    {
        const string source = """
            using Acacia.Editor.Build;

            namespace Studio
            {
                public sealed class NeedsName : BuildProcessor
                {
                    public NeedsName(string name) { }
                }

                public sealed class Hidden : BuildProcessor
                {
                    private Hidden() { }
                }

                public sealed class Generic<T> : BuildProcessor { }

                public static class Outer
                {
                    private sealed class Private : BuildProcessor { }
                }
            }
            """;

        EditorFixture fixture = RunEditorGenerator(source);

        string[] messages = fixture
            .Errors.Where(diagnostic => diagnostic.Id == "ACACIA701")
            .Select(diagnostic => diagnostic.GetMessage())
            .ToArray();
        string[] expected = new[] { "Studio.NeedsName", "Studio.Hidden", "Studio.Generic<T>", "Studio.Outer.Private" }
            .Select(type =>
                $"BuildProcessor '{type}' must be a non-generic type its assembly can reach, "
                + "with a parameterless constructor it can call, so the editor can create it."
            )
            .ToArray();
        Assert.Equal(
            expected.OrderBy(message => message, StringComparer.Ordinal),
            messages.OrderBy(message => message, StringComparer.Ordinal)
        );
        Assert.DoesNotContain("EditorDeclarations.g.cs", fixture.GeneratedFiles);
    }
}
