using System.Collections.Immutable;
using System.Globalization;
using Microsoft.CodeAnalysis;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// A data asset loads through its tree codec, so a field the codec cannot store is a
/// compile error at the field that names the asset, the field path and the type.
/// </summary>
public partial class SourceGeneratorTests
{
    [Theory]
    [InlineData(
        "public Upgrade Next = new();",
        "public sealed class Upgrade { public int Level; }",
        "ACAPERSIST003",
        "Next",
        "field 'Next' uses 'Game.Upgrade' (a class or struct stored by value must be [Serializable])")]
    [InlineData(
        "public Holder Outer = new();",
        "[Serializable] public sealed class Holder { public Upgrade Inner = new(); }\npublic sealed class Upgrade { public int Level; }",
        "ACAPERSIST003",
        "Outer",
        "field 'Outer.Inner' uses 'Game.Upgrade' (a class or struct stored by value must be [Serializable])")]
    [InlineData(
        "public object Anything = new();",
        "",
        "ACAPERSIST001",
        "Anything",
        "field 'Anything' uses 'object' (the type has no tree encoding)")]
    [InlineData(
        "public Upgrade[] Upgrades = Array.Empty<Upgrade>();",
        "[Serializable] public sealed class Upgrade { private Upgrade() { } public int Level; }",
        "ACAPERSIST001",
        "Upgrades",
        "field 'Upgrades' uses 'Game.Upgrade' (the type needs an accessible parameterless constructor)")]
    [InlineData(
        "[SerializeField] private Hidden hidden = new();\n[Serializable] private sealed class Hidden { public int Level; }",
        "",
        "ACAPERSIST002",
        "hidden",
        "field 'hidden' uses 'Game.Weapon.Hidden' (generated code cannot name the type)")]
    public void DataAssets_AFieldTheTreeCannotStoreIsAnError(string members, string types, string id, string at, string message)
    {
        string source = $$"""
            using System;
            using Acacia.Engine;

            namespace Game
            {
                {{types}}

                public sealed class Weapon : AcaciaData
                {
                    {{members}}
                }
            }
            """;

        RunTreeCodecGenerator(source, out _, out ImmutableArray<Diagnostic> diagnostics);

        Diagnostic error = Assert.Single(diagnostics);
        Assert.Equal((id, DiagnosticSeverity.Error), (error.Id, error.Severity));
        Assert.Equal(
            "Data asset 'Game.Weapon' cannot be loaded: " + message,
            error.GetMessage(CultureInfo.InvariantCulture));
        Assert.Equal(at, error.Location.SourceTree!.GetText(TestContext.Current.CancellationToken).ToString(error.Location.SourceSpan));
    }

    [Fact]
    public void DataAssets_WithoutACallableConstructorAreAnErrorAtTheType()
    {
        const string source = """
            using Acacia.Engine;

            namespace Game
            {
                public sealed class Weapon : AcaciaData
                {
                    private Weapon() { }
                    public int Level;
                }
            }
            """;

        RunTreeCodecGenerator(source, out _, out ImmutableArray<Diagnostic> diagnostics);

        Diagnostic error = Assert.Single(diagnostics);
        Assert.Equal("ACAPERSIST001", error.Id);
        Assert.Equal(
            "Data asset 'Game.Weapon' cannot be loaded: the type needs an accessible parameterless constructor",
            error.GetMessage(CultureInfo.InvariantCulture));
        Assert.Equal("Weapon", error.Location.SourceTree!.GetText(TestContext.Current.CancellationToken).ToString(error.Location.SourceSpan));
    }

    [Fact]
    public void DataAssets_RegisterAReadThroughTheirTreeCodec()
    {
        const string source = """
            using System;
            using Acacia.Engine;

            namespace Game
            {
                [Serializable]
                public sealed class Upgrade { public int Level; }

                public sealed class Weapon : AcaciaData
                {
                    public Upgrade Next = new();
                }
            }
            """;

        GeneratorRunResult result = RunDataAssetGenerator(source, out Compilation output, out ImmutableArray<Diagnostic> diagnostics);

        AssertNoErrors(diagnostics, output);
        string registration = Assert.Single(result.GeneratedSources, g => g.HintName == "DataRegistration.g.cs").SourceText.ToString();
        Assert.Contains("TreeSerializer.ReadInto(ref value, fields, TreeLoadMode.Strict);", registration, StringComparison.Ordinal);
        Assert.DoesNotContain("__PopulateNested_", registration, StringComparison.Ordinal);
    }
}
