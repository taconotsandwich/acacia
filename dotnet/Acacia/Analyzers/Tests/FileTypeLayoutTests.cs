using System.Collections.Immutable;
using Microsoft.CodeAnalysis;
using Xunit;

namespace Acacia.Analyzers.Tests;

public sealed class FileTypeLayoutTests
{
    [Fact]
    public async Task PassesValidSingleGenericPartialAndPrivateNestedTypes()
    {
        string generic = """
            namespace Acacia.Engine;
            public sealed class Box<T>
            {
                private sealed class PrivateHelper { }
                internal struct InternalHelper { }
            }
            """;
        string partialMain = """
            namespace Acacia.Engine;
            public partial class Widget { }
            """;
        string partialPart = """
            namespace Acacia.Engine;
            public partial class Widget { public int Size => 1; }
            """;
        string exemptAssemblyInfo = """
            using System.Runtime.CompilerServices;
            [assembly: InternalsVisibleTo("Tests")]
            """;

        ImmutableArray<Diagnostic> diags = await AnalyzerTestHarness.RunAsync(
            new FileTypeLayoutAnalyzer(),
            [
                ("/repo/dotnet/Acacia/Engine/Box.cs", generic),
                ("/repo/dotnet/Acacia/Engine/Widget.cs", partialMain),
                ("/repo/dotnet/Acacia/Engine/Widget.Layout.cs", partialPart),
                ("/repo/dotnet/Acacia/Engine/AssemblyInfo.cs", exemptAssemblyInfo),
            ]
        );

        Assert.Empty(diags);
    }

    [Fact]
    public async Task FlagsMultipleTopLevelTypesWrongFileNameCrossFolderPartialAndPublicNested()
    {
        string twoTypes = """
            namespace Acacia.Engine;
            public sealed class First { }
            public sealed class Second { }
            """;
        string wrongName = """
            namespace Acacia.Engine;
            public sealed class ActualName
            {
                public sealed class ExposedNested { }
            }
            """;
        string partA = """
            namespace Acacia.Engine;
            public partial class SplitType { }
            """;
        string partB = """
            namespace Acacia.Engine;
            public partial class SplitType { public int Value => 2; }
            """;

        ImmutableArray<Diagnostic> diags = await AnalyzerTestHarness.RunAsync(
            new FileTypeLayoutAnalyzer(),
            [
                ("/repo/dotnet/Acacia/Engine/First.cs", twoTypes),
                ("/repo/dotnet/Acacia/Engine/OtherName.cs", wrongName),
                ("/repo/dotnet/Acacia/Engine/SplitType.cs", partA),
                ("/repo/dotnet/Acacia/Engine/Subfolder/SplitType.Extra.cs", partB),
            ]
        );

        Assert.Contains(diags, d => d.Id == "ACAAPI004" && d.GetMessage().Contains("Second"));
        Assert.Contains(diags, d => d.Id == "ACAAPI004" && d.GetMessage().Contains("ActualName"));
        Assert.Contains(diags, d => d.Id == "ACAAPI004" && d.GetMessage().Contains("SplitType"));
        Assert.Contains(diags, d => d.Id == "ACAAPI005" && d.GetMessage().Contains("ExposedNested"));
    }

    [Fact]
    public async Task AllowsNestedSealedRecordVariantsOfAbstractRecordAndFlagsOtherPublicNestedTypes()
    {
        string goodDataEnum = """
            namespace Acacia.Engine;
            public abstract record TagPayload
            {
                public sealed record Float(float Value) : TagPayload;
                public sealed record Int(int Value) : TagPayload;
            }
            """;
        string badNested = """
            namespace Acacia.Engine;
            public abstract record BadOuter
            {
                public sealed record Unrelated(int X);
                public sealed class NestedHelper : BadOuter { }
            }
            """;

        ImmutableArray<Diagnostic> diags = await AnalyzerTestHarness.RunAsync(
            new FileTypeLayoutAnalyzer(),
            [
                ("/repo/dotnet/Acacia/Engine/TagPayload.cs", goodDataEnum),
                ("/repo/dotnet/Acacia/Engine/BadOuter.cs", badNested),
            ]
        );

        Assert.Equal(2, diags.Length);
        Assert.All(diags, d => Assert.Equal("ACAAPI005", d.Id));
        Assert.Contains(diags, d => d.GetMessage().Contains("Unrelated"));
        Assert.Contains(diags, d => d.GetMessage().Contains("NestedHelper"));
    }
}
