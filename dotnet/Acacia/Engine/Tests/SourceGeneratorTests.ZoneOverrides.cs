using System.Collections.Immutable;
using System.Text.Json;
using Acacia.SourceGenerator;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;
using Xunit;

namespace Acacia.Engine.Tests;

public partial class SourceGeneratorTests
{
    private static (
        GeneratorRunResult Result,
        Compilation Output,
        ImmutableArray<Diagnostic> Diagnostics
    ) RunZoneOverrideGenerator(string source)
    {
        SyntaxTree tree = CSharpSyntaxTree.ParseText(source);
        CSharpCompilation compilation = CSharpCompilation.Create(
            "ZoneOverrideGeneratorTestsAsm",
            new[] { tree },
            PlatformReferences(),
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary)
        );
        GeneratorDriver driver = CSharpGeneratorDriver.Create(
            new[] { new ZoneOverrideGenerator().AsSourceGenerator() }
        );
        driver = driver.RunGeneratorsAndUpdateCompilation(compilation, out Compilation output, out var diagnostics);
        return (driver.GetRunResult().Results.Single(), output, diagnostics);
    }

    [Fact]
    public void ZoneOverride_InfersColorEnumAndEmitsSortedZoneSchemaManifest()
    {
        const string source = """
            using Acacia.Engine;
            using Acacia.Engine.Mathematics;
            using Acacia.Engine.Zones;

            namespace Game.Zones
            {
                public enum QualityTier
                {
                    Low = 1,
                    High = 3,
                }

                [ZoneOverride(TypeName = "game.zones.ZuluLook", ResolveMode = ZoneResolveMode.Normalized)]
                public partial struct ZuluLook
                {
                    public ZuluLook() { }

                    [ZoneField(Blend = SettingBlend.Lerp, Label = "Tint", Units = "sRGB")]
                    public SettingOverride<Color> Tint { get; set; } = SettingOverride<Color>.Inherit(Color.White);

                    [ZoneField(Blend = SettingBlend.Step)]
                    public SettingOverride<QualityTier> Quality { get; set; } =
                        SettingOverride<QualityTier>.Inherit(QualityTier.Low);
                }

                [ZoneOverride(TypeName = "game.zones.AlphaLook", ResolveMode = ZoneResolveMode.Ordered)]
                public partial struct AlphaLook
                {
                    public AlphaLook() { }

                    [ZoneField(Blend = SettingBlend.Lerp, Range = new double[] { 0.0, 4.0 })]
                    public SettingOverride<float> Density { get; set; } = SettingOverride<float>.Inherit(0.5f);

                    [ZoneField(Blend = SettingBlend.Step, AssetType = "acacia.image.texture")]
                    public SettingOverride<AssetId> Lut { get; set; } = SettingOverride<AssetId>.Inherit(AssetId.Empty);

                    [ZoneField(Blend = SettingBlend.Step, NameScope = "rig")]
                    public SettingOverride<string> Rig { get; set; } = SettingOverride<string>.Inherit(string.Empty);
                }
            }
            """;

        var (result, output, diagnostics) = RunZoneOverrideGenerator(source);
        AssertNoErrors(diagnostics, output);

        var declarations = Assert.Single(result.GeneratedSources, s => s.HintName == "AcaciaZoneDeclarations.g.cs");
        Assert.Contains(
            "global::Acacia.Engine.CompilerServices.ZoneDeclarations.Declare(",
            declarations.SourceText.ToString()
        );
        var manifestSource = Assert.Single(result.GeneratedSources, s => s.HintName == "ZoneSchemaManifest.g.cs");
        string json = ExtractGeneratedConstString(manifestSource.SourceText.ToString(), "Json");
        using JsonDocument doc = JsonDocument.Parse(json);
        var schemas = doc.RootElement.GetProperty("schemas").EnumerateArray().ToArray();
        Assert.Equal(2, schemas.Length);
        Assert.Equal("game.zones.AlphaLook", schemas[0].GetProperty("typeName").GetString());
        Assert.Equal("Ordered", schemas[0].GetProperty("resolveMode").GetString());
        Assert.Equal("game.zones.ZuluLook", schemas[1].GetProperty("typeName").GetString());
        Assert.Equal("Normalized", schemas[1].GetProperty("resolveMode").GetString());

        var zuluFields = schemas[1].GetProperty("fields").EnumerateArray().ToArray();
        Assert.Equal("Color", zuluFields[0].GetProperty("valueKind").GetString());
        Assert.Equal("Enum", zuluFields[1].GetProperty("valueKind").GetString());
        var enumValues = zuluFields[1].GetProperty("enumValues").EnumerateArray().ToArray();
        Assert.Equal(2, enumValues.Length);
        Assert.Equal("Low", enumValues[0].GetProperty("name").GetString());
        Assert.Equal(1, enumValues[0].GetProperty("value").GetInt32());
    }

    [Fact]
    public void ZoneOverride_RejectsValueKindSelectorAndInvalidMetadata()
    {
        const string valueKindAttempt = """
            using Acacia.Engine;
            using Acacia.Engine.Mathematics;
            using Acacia.Engine.Zones;

            namespace Game.Bad
            {
                [ZoneOverride(TypeName = "game.bad.LegacySelector", ResolveMode = ZoneResolveMode.Ordered)]
                public partial struct LegacySelector
                {
                    [ZoneField(Blend = SettingBlend.Lerp, ValueKind = SettingValueKind.Color)]
                    public SettingOverride<Color> Tint;
                }
            }
            """;
        var (_, badSelectorOutput, _) = RunZoneOverrideGenerator(valueKindAttempt);
        Assert.Contains(badSelectorOutput.GetDiagnostics(TestContext.Current.CancellationToken), d =>
            d.Severity == DiagnosticSeverity.Error
            && (d.Id == "CS0246" || d.Id == "CS0117")
            && d.GetMessage().Contains("ValueKind", StringComparison.Ordinal)
        );

        const string invalidDecls = """
            using Acacia.Engine;
            using Acacia.Engine.Zones;

            namespace Game.Invalid
            {
                public enum SmallMode : byte { A = 0 }

                [ZoneOverride(TypeName = "game.invalid.Duplicate", ResolveMode = ZoneResolveMode.Ordered)]
                public partial struct FirstDup
                {
                    [ZoneField(Blend = SettingBlend.Lerp)]
                    public SettingOverride<bool> Flag;
                }

                [ZoneOverride(TypeName = "game.invalid.Duplicate", ResolveMode = ZoneResolveMode.Ordered)]
                public partial struct SecondDup
                {
                    [ZoneField(Blend = SettingBlend.Step)]
                    public SettingOverride<SmallMode> Mode;
                }
            }
            """;
        var (_, _, diagnostics) = RunZoneOverrideGenerator(invalidDecls);
        Assert.Contains(diagnostics, d =>
            d.Id == "ACACIA_ZONE001" && d.GetMessage().Contains("Lerp", StringComparison.Ordinal)
        );
        Assert.Contains(diagnostics, d =>
            d.Id == "ACACIA_ZONE001" && d.GetMessage().Contains("Unsupported zone field kind", StringComparison.Ordinal)
        );
    }
}
