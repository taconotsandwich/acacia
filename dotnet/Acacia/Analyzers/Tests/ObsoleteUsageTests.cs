using System.Collections.Immutable;
using Microsoft.CodeAnalysis;
using Xunit;

namespace Acacia.Analyzers.Tests;

public sealed class ObsoleteUsageTests
{
    [Fact]
    public async Task PassesWithoutObsolete()
    {
        string source = """
            namespace Acacia.Engine;
            public sealed class CleanType
            {
                public int Value { get; set; }
                public void Run() { }
            }
            """;

        ImmutableArray<Diagnostic> diags = await AnalyzerTestHarness.RunAsync(
            new ObsoleteUsageAnalyzer(),
            [("/repo/dotnet/Acacia/Engine/CleanType.cs", source)]
        );

        Assert.Empty(diags);
    }

    [Fact]
    public async Task FlagsObsoleteOnTypesAndMembers()
    {
        string source = """
            using System;
            namespace Acacia.Engine;
            [Obsolete("renamed")]
            public sealed class OldType
            {
                [Obsolete]
                public void OldMethod() { }
            }
            """;

        ImmutableArray<Diagnostic> diags = await AnalyzerTestHarness.RunAsync(
            new ObsoleteUsageAnalyzer(),
            [("/repo/dotnet/Acacia/Engine/OldType.cs", source)]
        );

        Assert.Equal(2, diags.Length);
        Assert.All(diags, d => Assert.Equal("ACAAPI006", d.Id));
    }
}
