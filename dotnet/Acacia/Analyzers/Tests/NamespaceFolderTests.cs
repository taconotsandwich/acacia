using System.Collections.Immutable;
using Microsoft.CodeAnalysis;
using Xunit;

namespace Acacia.Analyzers.Tests;

public sealed class NamespaceFolderTests
{
    [Fact]
    public async Task PassesMatchingNamespaceAndExemptFiles()
    {
        string good = """
            namespace Acacia.Engine.Physics2D;
            public sealed class Body2D { }
            """;
        string generated = """
            namespace Wrong.Namespace;
            public sealed class GeneratedStub { }
            """;
        string topLevelProgram = """
            System.Console.WriteLine("ok");
            """;

        string linkedShared = """
            namespace Acacia.Shared;
            public sealed class SharedHelper { }
            """;

        ImmutableArray<Diagnostic> diags = await AnalyzerTestHarness.RunAsync(
            new NamespaceFolderAnalyzer(),
            [
                ("/repo/dotnet/Acacia/Engine/Physics2D/Body2D.cs", good),
                ("/repo/dotnet/Acacia/Engine/Physics2D/Body2D.g.cs", generated),
                ("/repo/dotnet/Acacia/Engine/Program.cs", topLevelProgram),
                ("/repo/dotnet/Acacia/SourceGenerator/../Shared/SharedHelper.cs", linkedShared),
            ]
        );

        Assert.Empty(diags);
    }

    [Fact]
    public async Task FlagsMismatchedAndMissingNamespace()
    {
        string mismatched = """
            namespace Acacia.Engine;
            public sealed class Body2D { }
            """;
        string missing = """
            public sealed class GlobalType { }
            """;

        ImmutableArray<Diagnostic> diags = await AnalyzerTestHarness.RunAsync(
            new NamespaceFolderAnalyzer(),
            [
                ("/repo/dotnet/Acacia/Engine/Physics2D/Body2D.cs", mismatched),
                ("/repo/dotnet/Acacia/Engine/GlobalType.cs", missing),
            ]
        );

        Assert.Equal(2, diags.Length);
        Assert.All(diags, d => Assert.Equal("ACAAPI003", d.Id));
    }

    [Fact]
    public async Task AcceptsAnIfSwitchedNamespaceOnlyWhenABranchKeepsTheFolderNamespace()
    {
        string switchedAway = """
            #if true
            namespace Acacia.Tooling
            #else
            namespace Acacia.Engine
            #endif
            {
                public static class Icons { }
            }
            """;
        string switchedFileScoped = """
            #if true
            namespace Acacia.SourceGenerator;
            #else
            namespace Acacia.Shared;
            #endif
            public static class Hash { }
            """;
        string neitherBranch = """
            #if true
            namespace Acacia.Tooling
            #else
            namespace Acacia.Other
            #endif
            {
                public static class Stray { }
            }
            """;

        ImmutableArray<Diagnostic> diags = await AnalyzerTestHarness.RunAsync(
            new NamespaceFolderAnalyzer(),
            [
                ("/repo/dotnet/Acacia/Engine/Icons.cs", switchedAway),
                ("/repo/dotnet/Acacia/Shared/Hash.cs", switchedFileScoped),
                ("/repo/dotnet/Acacia/Engine/Stray.cs", neitherBranch),
            ]
        );

        Diagnostic only = Assert.Single(diags);
        Assert.Equal("ACAAPI003", only.Id);
        Assert.Contains("Acacia.Tooling", only.GetMessage());
        Assert.Contains("Stray", only.Location.SourceTree!.FilePath);
    }
}
