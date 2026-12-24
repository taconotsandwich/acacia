using System.Collections.Immutable;
using Acacia.SourceGenerator;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;
using Xunit;

namespace Acacia.Engine.Tests;

public partial class SourceGeneratorTests
{
    [Fact]
    public void MaterialBindingsGenerator_EmitsTypedProjectMaterialProperties()
    {
        const string asset = """
type = "acacia.material.materialshader"
managed_type = "Game.Rendering.CharacterSurfaceMaterial"
shader = "d73c6760-7ca4-4c69-af7e-e2f41d078127"

[[properties]]
kind = "color"
name = "base_color"

[[properties]]
kind = "float"
name = "rim_width"

[[properties]]
kind = "vec3"
name = "light_direction"

[[properties]]
kind = "texture"
name = "albedo_texture"
sampler = "main_sampler"
""";

        GeneratorRunResult result = RunMaterialGenerator(
            new InMemoryAdditionalText("/tmp/CharacterSurface.acaciadata", asset),
            out Compilation output,
            out ImmutableArray<Diagnostic> diagnostics
        );

        Assert.DoesNotContain(diagnostics, diagnostic => diagnostic.Severity == DiagnosticSeverity.Error);
        Assert.DoesNotContain(output.GetDiagnostics(TestContext.Current.CancellationToken), diagnostic =>
            diagnostic.Severity == DiagnosticSeverity.Error
        );
        GeneratedSourceResult generated = Assert.Single(result.GeneratedSources);
        string source = generated.SourceText.ToString();

        Assert.Contains("namespace Game.Rendering;", source);
        Assert.Contains("public sealed class CharacterSurfaceMaterial : ProjectMaterial", source);
        Assert.Contains("public CharacterSurfaceMaterial(MaterialOverrides overrides) : base(overrides)", source);
        Assert.Contains("private static readonly MaterialPropertyKey BaseColorKey = new(\"base_color\");", source);
        Assert.Contains(
            "private static readonly MaterialPropertyKey AlbedoTextureKey = new(\"albedo_texture\");",
            source
        );
        Assert.DoesNotContain("BindingSignature", source);
        Assert.Contains("public Color BaseColor", source);
        Assert.Contains("get => GetColor(BaseColorKey);", source);
        Assert.Contains("set => SetFloat(RimWidthKey, value);", source);
        Assert.Contains("public Vector3 LightDirection", source);
        Assert.Contains("public TextureRef AlbedoTexture", source);
        Assert.Contains("get => GetTexture(AlbedoTextureKey);", source);
    }

    [Fact]
    public void MaterialBindingsGenerator_RejectsDuplicateManagedTypes()
    {
        const string first = """
type = "acacia.material.materialshader"
managed_type = "Game.SharedMaterial"
""";
        const string second = """
type = "acacia.material.materialshader"
managed_type = "Game.SharedMaterial"
""";

        GeneratorRunResult result = RunMaterialGenerator(
            new InMemoryAdditionalText("/tmp/first.acaciadata", first),
            new InMemoryAdditionalText("/tmp/second.acaciadata", second),
            out _,
            out _
        );

        Assert.Contains(result.Diagnostics, diagnostic => diagnostic.Id == "ACACIA302");
    }

    [Fact]
    public void MaterialBindingsGenerator_RejectsReservedManagedTypeSegments()
    {
        const string asset = """
type = "acacia.material.materialshader"
managed_type = "Game.namespace.SurfaceMaterial"
""";

        GeneratorRunResult result = RunMaterialGenerator(
            new InMemoryAdditionalText("/tmp/reserved.acaciadata", asset),
            out _,
            out _
        );

        Assert.Contains(result.Diagnostics, diagnostic => diagnostic.Id == "ACACIA301");
    }

    [Fact]
    public void MaterialBindingsGenerator_ServerBuildWithoutRenderingSkipsDescriptors()
    {
        GeneratorRunResult result = RunServerBuildWithoutEngine(
            new MaterialBindingsGenerator().AsSourceGenerator(),
            "type = \"acacia.material.materialshader\"\nmanaged_type = \"Game.Surface\""
        );

        Assert.Empty(result.GeneratedSources);
        Assert.Empty(result.Diagnostics);
    }

    // A server build's compilation without Acacia.Engine, standing in for a server engine assembly
    // that leaves out the descriptor's package.
    private static GeneratorRunResult RunServerBuildWithoutEngine(ISourceGenerator generator, string descriptor)
    {
        CSharpCompilation compilation = CSharpCompilation.Create(
            "ServerBuildDescriptorTest",
            references: TrustedPlatformReferences.Framework,
            options: new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary)
        );
        GeneratorDriver driver = CSharpGeneratorDriver.Create(
            [generator],
            additionalTexts: [new InMemoryAdditionalText("/project/Descriptor.acaciadata", descriptor)],
            parseOptions: new CSharpParseOptions(preprocessorSymbols: ["ACACIA_SERVER"])
        );
        driver = driver.RunGenerators(compilation, TestContext.Current.CancellationToken);
        return Assert.Single(driver.GetRunResult().Results);
    }

    private static GeneratorRunResult RunMaterialGenerator(
        InMemoryAdditionalText additionalText,
        out Compilation output,
        out ImmutableArray<Diagnostic> diagnostics
    ) => RunMaterialGenerator(additionalText, null, out output, out diagnostics);

    private static GeneratorRunResult RunMaterialGenerator(
        InMemoryAdditionalText first,
        InMemoryAdditionalText? second,
        out Compilation output,
        out ImmutableArray<Diagnostic> diagnostics
    )
    {
        SyntaxTree tree = CSharpSyntaxTree.ParseText("namespace Test { }");
        CSharpCompilation compilation = CSharpCompilation.Create(
            "MaterialBindingsGeneratorTest",
            new[] { tree },
            PlatformReferences(),
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary)
        );
        AdditionalText[] additionalTexts = second == null ? new[] { first } : new[] { first, second };
        GeneratorDriver driver = CSharpGeneratorDriver.Create(
            new[] { new MaterialBindingsGenerator().AsSourceGenerator() },
            additionalTexts: additionalTexts
        );
        driver = driver.RunGeneratorsAndUpdateCompilation(compilation, out output, out diagnostics);
        return Assert.Single(driver.GetRunResult().Results);
    }

    [Fact]
    public void MangledNames_MaterialHintNamesStayDistinct()
    {
        const string first = """
            type = "acacia.material.materialshader"
            managed_type = "A.B_C"
            """;
        const string second = """
            type = "acacia.material.materialshader"
            managed_type = "A_B.C"
            """;

        GeneratorRunResult result = RunMaterialGenerator(
            new InMemoryAdditionalText("/tmp/first.acaciadata", first),
            new InMemoryAdditionalText("/tmp/second.acaciadata", second),
            out Compilation output,
            out _
        );

        Assert.Null(result.Exception);
        Assert.Equal(2, result.GeneratedSources.Length);
        Assert.DoesNotContain(output.GetDiagnostics(TestContext.Current.CancellationToken), d =>
            d.Severity == DiagnosticSeverity.Error
        );
    }
}
