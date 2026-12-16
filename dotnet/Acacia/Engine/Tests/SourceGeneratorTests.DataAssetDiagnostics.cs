using System.Collections.Immutable;
using System.Globalization;
using Microsoft.CodeAnalysis;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// A data asset loads through its tree codec, so a field the codec cannot store is a
/// compile error (ACASER001) at the field that names the field path, the asset and the type,
/// and a data asset the codec cannot create is one (ACASER005) at the type.
/// </summary>
public partial class SourceGeneratorTests
{
    [Theory]
    [InlineData(
        "public Upgrade Next = new();",
        "public sealed class Upgrade { public int Level; }",
        "Next",
        "Field 'Next' on 'Game.Weapon' uses 'Game.Upgrade', which a data asset cannot store: a class or struct stored "
            + "by value must be [Serializable]"
    )]
    [InlineData(
        "public Holder Outer = new();",
        "[Serializable] public sealed class Holder { public Upgrade Inner = new(); }\npublic sealed class Upgrade { "
            + "public int Level; }",
        "Outer",
        "Field 'Outer.Inner' on 'Game.Weapon' uses 'Game.Upgrade', which a data asset cannot store: a class or struct "
            + "stored by value must be [Serializable]"
    )]
    [InlineData(
        "public object Anything = new();",
        "",
        "Anything",
        "Field 'Anything' on 'Game.Weapon' uses 'object', which a data asset cannot store: the type has no tree "
            + "encoding"
    )]
    [InlineData(
        "public Upgrade[] Upgrades = Array.Empty<Upgrade>();",
        "[Serializable] public sealed class Upgrade { private Upgrade() { } public int Level; }",
        "Upgrades",
        "Field 'Upgrades' on 'Game.Weapon' uses 'Game.Upgrade', which a data asset cannot store: the type needs an "
            + "accessible parameterless constructor"
    )]
    [InlineData(
        "[SerializeField] private Hidden hidden = new();\n[Serializable] private sealed class Hidden { public int "
            + "Level; }",
        "",
        "hidden",
        "Field 'hidden' on 'Game.Weapon' uses 'Game.Weapon.Hidden', which a data asset cannot store: generated code "
            + "cannot name the type"
    )]
    public void DataAssets_AFieldTheTreeCannotStoreIsAnError(string members, string types, string at, string message)
    {
        string source = $$"""
            using System;
            using Acacia.Engine;

            namespace Game
            {
                {{types}}

                public sealed class Weapon : AcaciaDataAsset
                {
                    {{members}}
                }
            }
            """;

        RunTreeCodecGenerator(source, out _, out ImmutableArray<Diagnostic> diagnostics);

        Diagnostic error = Assert.Single(diagnostics);
        Assert.Equal(("ACASER001", DiagnosticSeverity.Error), (error.Id, error.Severity));
        Assert.Equal(message, error.GetMessage(CultureInfo.InvariantCulture));
        Assert.Equal(
            at,
            error
                .Location.SourceTree!.GetText(TestContext.Current.CancellationToken)
                .ToString(error.Location.SourceSpan)
        );
    }

    [Fact]
    public void DataAssets_WithoutACallableConstructorAreAnErrorAtTheType()
    {
        const string source = """
            using Acacia.Engine;

            namespace Game
            {
                public sealed class Weapon : AcaciaDataAsset
                {
                    private Weapon() { }
                    public int Level;
                }
            }
            """;

        RunTreeCodecGenerator(source, out _, out ImmutableArray<Diagnostic> diagnostics);

        Diagnostic error = Assert.Single(diagnostics);
        Assert.Equal("ACASER005", error.Id);
        Assert.Equal(
            "'Game.Weapon' cannot be stored as a data asset: the type needs an accessible parameterless constructor",
            error.GetMessage(CultureInfo.InvariantCulture)
        );
        Assert.Equal(
            "Weapon",
            error
                .Location.SourceTree!.GetText(TestContext.Current.CancellationToken)
                .ToString(error.Location.SourceSpan)
        );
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

                public sealed class Weapon : AcaciaDataAsset
                {
                    public Upgrade Next = new();
                }
            }
            """;

        GeneratorRunResult result = RunDataAssetGenerator(
            source,
            out Compilation output,
            out ImmutableArray<Diagnostic> diagnostics
        );

        AssertNoErrors(diagnostics, output);
        string registration = Assert
            .Single(result.GeneratedSources, g => g.HintName == "DataRegistration.g.cs")
            .SourceText.ToString();
        Assert.Contains("TreeSerializer.ReadDataAsset(ref value, fields);", registration, StringComparison.Ordinal);
        Assert.DoesNotContain("__PopulateNested_", registration, StringComparison.Ordinal);
    }

    [Fact]
    public void DataAssets_RegisterNativelyUnderTheNameTheirFilesCarry()
    {
        const string source = """
            using Acacia.Engine;

            namespace Game
            {
                public sealed class Weapon : AcaciaDataAsset
                {
                    public int Level;
                }
            }
            """;

        GeneratorRunResult result = RunDataAssetGenerator(
            source,
            out Compilation output,
            out ImmutableArray<Diagnostic> diagnostics
        );

        AssertNoErrors(diagnostics, output);
        string registration = Assert
            .Single(result.GeneratedSources, g => g.HintName == "DataRegistration.g.cs")
            .SourceText.ToString();
        Assert.Matches("""ScriptRuntime\.RegisterDataType\(0x[0-9A-F]{16}UL, "Weapon"\);""", registration);
    }
}
