using Microsoft.CodeAnalysis;
using Xunit;

namespace Acacia.Engine.Tests;

public partial class SourceGeneratorTests
{
    [Fact]
    public void PersistenceGenerator_RequiresSerializableSaveAndOptionsRoots()
    {
        const string userCode = """
            using Acacia.Engine.Persistence;

            namespace MyGame
            {
                [Options]
                public sealed class PlainOptions { public int Volume = 3; }

                public sealed class PlainSave { public int Score; }

                public static class Boot
                {
                    public static void Run() => SaveSystem.Register<PlainSave>();
                }
            }
            """;

        GeneratorRunResult result = RunPersistenceGenerator(userCode, out _, out var diagnostics);

        Assert.Equal(
            new[]
            {
                "ACAPERSIST003: Persistence type 'MyGame.PlainOptions' cannot be stored: the type must be marked [Serializable]",
                "ACAPERSIST003: Persistence type 'MyGame.PlainSave' cannot be stored: the type must be marked [Serializable]",
            },
            PersistenceErrors(diagnostics));
        Assert.Empty(result.GeneratedSources);
    }

    [Fact]
    public void PersistenceGenerator_RequiresCallableConstructorOnRoots()
    {
        const string userCode = """
            using System;
            using Acacia.Engine.Persistence;

            namespace MyGame
            {
                [Serializable, Options]
                public sealed class LockedOptions
                {
                    private LockedOptions() { }
                    public int Volume = 3;
                }
            }
            """;

        GeneratorRunResult result = RunPersistenceGenerator(userCode, out _, out var diagnostics);

        Assert.Equal(
            new[]
            {
                "ACAPERSIST001: Persistence type 'MyGame.LockedOptions' cannot be stored: the type needs an accessible parameterless constructor",
            },
            PersistenceErrors(diagnostics));
        Assert.Empty(result.GeneratedSources);
    }

    private static string[] PersistenceErrors(IEnumerable<Diagnostic> diagnostics) =>
        diagnostics
            .Where(diagnostic => diagnostic.Severity == DiagnosticSeverity.Error)
            .Select(diagnostic => diagnostic.Id + ": " + diagnostic.GetMessage())
            .OrderBy(text => text, StringComparer.Ordinal)
            .ToArray();
}
