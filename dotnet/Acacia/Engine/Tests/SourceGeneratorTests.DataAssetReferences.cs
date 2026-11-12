using System.Collections.Immutable;
using System.Globalization;
using Microsoft.CodeAnalysis;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// A data asset names a <c>[Reference]</c> implementation with the <c>type</c> key by its short
/// name, so the implementations a data asset reaches need distinct short names and no field
/// named <c>type</c>.
/// </summary>
public partial class SourceGeneratorTests
{
    private const string AbilityActions = """
        [Serializable] public abstract class AbilityAction { }
        namespace Fire { [Serializable] public sealed class ApplyDamageAction : AbilityAction { public float Amount; } }
        namespace Ice { [Serializable] public sealed class ApplyDamageAction : AbilityAction { public float Amount; } }
        """;

    [Fact]
    public void DataAssets_TwoReferenceImplementationsWithOneShortNameAreAnError()
    {
        string source = AbilitySource(AbilityActions, """
            [Serializable] public sealed class Step { [Reference] public AbilityAction? Action; }

            public sealed class AbilityData : AcaciaData
            {
                [Reference] public List<AbilityAction> actions = new();
                public List<Step> steps = new();
            }
            """);

        RunTreeCodecGenerator(source, out _, out ImmutableArray<Diagnostic> diagnostics);

        Diagnostic error = Assert.Single(diagnostics);
        Assert.Equal(("ACASER002", DiagnosticSeverity.Error), (error.Id, error.Severity));
        Assert.Equal(
            "'[Reference]' base 'AbilityAction' has two implementations named 'ApplyDamageAction'",
            error.GetMessage(CultureInfo.InvariantCulture));
        Assert.Equal("actions", LocationText(error));
    }

    [Fact]
    public void DataAssets_ReachedThroughAValueAlsoNeedDistinctShortNames()
    {
        string source = AbilitySource(AbilityActions, """
            [Serializable] public sealed class Step { [Reference] public AbilityAction? Action; }

            public sealed class AbilityData : AcaciaData
            {
                public Step step = new();
            }
            """);

        RunTreeCodecGenerator(source, out _, out ImmutableArray<Diagnostic> diagnostics);

        Diagnostic error = Assert.Single(diagnostics);
        Assert.Equal("ACASER002", error.Id);
        Assert.Equal("Action", LocationText(error));
    }

    [Fact]
    public void ShortNamesMatterOnlyForReferencesADataAssetReaches()
    {
        string source = AbilitySource(AbilityActions, """
            [Serializable] public sealed class SaveState { [Reference] public List<AbilityAction> actions = new(); }
            """);

        RunTreeCodecGenerator(source, out Compilation output, out ImmutableArray<Diagnostic> diagnostics);

        AssertNoErrors(diagnostics, output);
    }

    [Fact]
    public void DataAssets_AReferenceImplementationWithAFieldNamedTypeIsAnError()
    {
        string source = AbilitySource(
            "[Serializable] public abstract class AbilityAction { }\n" +
            "[Serializable] public sealed class Rename : AbilityAction { public string type = \"\"; }",
            """
            public sealed class AbilityData : AcaciaData
            {
                [Reference] public AbilityAction? action;
            }
            """);

        RunTreeCodecGenerator(source, out _, out ImmutableArray<Diagnostic> diagnostics);

        Diagnostic error = Assert.Single(diagnostics);
        Assert.Equal(("ACASER004", DiagnosticSeverity.Error), (error.Id, error.Severity));
        Assert.Equal(
            "'type' is a reserved key in data assets; '[Reference]' implementations cannot have a field named 'type'",
            error.GetMessage(CultureInfo.InvariantCulture));
        Assert.Equal("type", LocationText(error));
    }

    [Fact]
    public void DataAssets_AnOrdinaryFieldMayBeNamedType()
    {
        string source = AbilitySource(
            "[Serializable] public sealed class DamageTypeRule { public string type = \"\"; public float multiplier = 1f; }",
            """
            public sealed class CombatRulesConfig : AcaciaData
            {
                public List<DamageTypeRule> rules = new();
            }
            """);

        RunTreeCodecGenerator(source, out Compilation output, out ImmutableArray<Diagnostic> diagnostics);

        AssertNoErrors(diagnostics, output);
    }

    [Fact]
    public void DataAssets_ReadReferencesByTheirShortOrCanonicalName()
    {
        string source = AbilitySource(
            "[Serializable] public abstract class AbilityAction { }\n" +
            "[Serializable] public sealed class ApplyHealAction : AbilityAction { public float amount; }",
            """
            public sealed class AbilityData : AcaciaData
            {
                [Reference] public List<AbilityAction> actions = new();
            }
            """);

        GeneratorRunResult result = RunTreeCodecGenerator(source, out Compilation output, out ImmutableArray<Diagnostic> diagnostics);

        AssertNoErrors(diagnostics, output);
        string codecs = Assert.Single(result.GeneratedSources).SourceText.ToString();
        Assert.Contains("= { \"ApplyHealAction\", \"Game.ApplyHealAction\" };", codecs, StringComparison.Ordinal);
        Assert.Contains("string type = r.TypeName(table, N_", codecs, StringComparison.Ordinal);
    }

    private static string AbilitySource(string types, string members) => $$"""
        using System;
        using System.Collections.Generic;
        using Acacia.Engine;

        namespace Game
        {
            {{types}}

            {{members}}
        }
        """;

    private static string LocationText(Diagnostic diagnostic) =>
        diagnostic.Location.SourceTree!.GetText(TestContext.Current.CancellationToken).ToString(diagnostic.Location.SourceSpan);
}
