using Acacia.SourceGenerator;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;
using Xunit;

namespace Acacia.Engine.Tests;

public partial class SourceGeneratorTests
{
    // Signature of the two-target set used below. The Rust importer and the
    // runtime hash the same bytes, so this literal is the cross-language
    // contract and must not drift with a refactor of the generator.
    private const ulong LapwingHeadSignature = 5149187381057216978UL;

    // Signature of a binding with no targets: the domain prefix on its own.
    private const ulong EmptyBindingSignature = 2182486088686655524UL;

    private const string LapwingHeadDescriptor = """
type = "acacia.animation3d.morphbinding"
class_name = "LapwingHeadMorphs"
model = "characters/lapwing.fbx"
node = "Head"

[[targets]]
name = "vrc.v_aa"

[[targets]]
name = "vrc.v_ih"
""";

    [Fact]
    public void MorphBindingsGenerator_EmitsTypedMorphBindingProperties()
    {
        GeneratorRunResult result = RunMorphGenerator(
            "Lapwing.Game",
            new InMemoryAdditionalText("/tmp/LapwingHead.acaciadata", LapwingHeadDescriptor));

        Assert.Empty(result.Diagnostics);
        GeneratedSourceResult generated = Assert.Single(result.GeneratedSources);
        Assert.Equal("Lapwing_Game_LapwingHeadMorphs.Morphs.g.cs", generated.HintName);
        string source = generated.SourceText.ToString();

        Assert.Contains("namespace Lapwing.Game;", source);
        Assert.Contains("public sealed class LapwingHeadMorphs : ImportedMorphBinding", source);
        Assert.Contains($"private const ulong BindingSignature = {LapwingHeadSignature}UL;", source);
        Assert.Contains(
            "private LapwingHeadMorphs(SkinnedMeshRenderer3D renderer) : base(renderer, BindingSignature)",
            source);
        Assert.Contains(
            "public static LapwingHeadMorphs Bind(SkinnedMeshRenderer3D renderer) => new(renderer);",
            source);
        Assert.Contains("public float VrcVAa", source);
        Assert.Contains("get => Get(\"vrc.v_aa\");", source);
        Assert.Contains("set => Set(\"vrc.v_aa\", value);", source);
        Assert.Contains("public float VrcVIh", source);
        Assert.Contains("get => Get(\"vrc.v_ih\");", source);

        // Properties follow descriptor order, unlike the order-free signature.
        Assert.True(
            source.IndexOf("VrcVAa", StringComparison.Ordinal)
            < source.IndexOf("VrcVIh", StringComparison.Ordinal));
    }

    [Fact]
    public void MorphBindingsGenerator_EmitsCodeThatCompilesAgainstTheEngine()
    {
        GeneratorRunResult result = RunMorphGenerator(
            "Lapwing.Game",
            out Compilation output,
            new InMemoryAdditionalText("/tmp/LapwingHead.acaciadata", LapwingHeadDescriptor));

        Assert.Empty(result.Diagnostics);
        Assert.DoesNotContain(
            output.GetDiagnostics(TestContext.Current.CancellationToken),
            diagnostic => diagnostic.Severity == DiagnosticSeverity.Error);
    }

    [Fact]
    public void MorphBindingsGenerator_SignatureIgnoresTargetOrder()
    {
        const string reversed = """
type = "acacia.animation3d.morphbinding"
class_name = "LapwingHeadMorphs"

[[targets]]
name = "vrc.v_ih"

[[targets]]
name = "vrc.v_aa"
""";

        GeneratorRunResult result = RunMorphGenerator(
            "Lapwing.Game",
            new InMemoryAdditionalText("/tmp/LapwingHeadReversed.acaciadata", reversed));

        string source = Assert.Single(result.GeneratedSources).SourceText.ToString();
        Assert.Contains($"private const ulong BindingSignature = {LapwingHeadSignature}UL;", source);
        Assert.True(
            source.IndexOf("VrcVIh", StringComparison.Ordinal)
            < source.IndexOf("VrcVAa", StringComparison.Ordinal));
    }

    [Fact]
    public void MorphBindingsGenerator_FallsBackToGeneratedNamespaceWithoutRootNamespace()
    {
        const string descriptor = """
type = "acacia.animation3d.morphbinding"
class_name = "EmptyMorphs"
""";

        GeneratorRunResult result = RunMorphGenerator(
            null,
            new InMemoryAdditionalText("/tmp/Empty.acaciadata", descriptor));

        Assert.Empty(result.Diagnostics);
        GeneratedSourceResult generated = Assert.Single(result.GeneratedSources);
        Assert.Equal("Acacia_Generated_EmptyMorphs.Morphs.g.cs", generated.HintName);
        string source = generated.SourceText.ToString();
        Assert.Contains("namespace Acacia.Generated;", source);
        Assert.Contains($"private const ulong BindingSignature = {EmptyBindingSignature}UL;", source);
    }

    [Fact]
    public void MorphBindingsGenerator_IgnoresMaterialDescriptors()
    {
        const string material = """
type = "acacia.material.materialshader"
managed_type = "Game.Rendering.CharacterSurfaceMaterial"

[[properties]]
kind = "float"
name = "rim_width"
""";

        GeneratorRunResult result = RunMorphGenerator(
            "Lapwing.Game",
            new InMemoryAdditionalText("/tmp/CharacterSurface.acaciadata", material));

        Assert.Empty(result.Diagnostics);
        Assert.Empty(result.GeneratedSources);
    }

    [Fact]
    public void MorphBindingsGenerator_RejectsMissingClassName()
    {
        const string descriptor = """
type = "acacia.animation3d.morphbinding"
model = "characters/lapwing.fbx"
""";

        AssertInvalidMorphDescriptor(descriptor, "'class_name' field is required");
    }

    [Fact]
    public void MorphBindingsGenerator_RejectsNonIdentifierClassName()
    {
        const string descriptor = """
type = "acacia.animation3d.morphbinding"
class_name = "Lapwing.Head"
""";

        AssertInvalidMorphDescriptor(descriptor, "is not a valid C# identifier");
    }

    [Fact]
    public void MorphBindingsGenerator_RejectsTargetWithoutName()
    {
        const string descriptor = """
type = "acacia.animation3d.morphbinding"
class_name = "LapwingHeadMorphs"

[[targets]]
weight = 1.0
""";

        AssertInvalidMorphDescriptor(descriptor, "requires a string 'name' field");
    }

    [Fact]
    public void MorphBindingsGenerator_RejectsTargetsSharingAPropertyName()
    {
        const string descriptor = """
type = "acacia.animation3d.morphbinding"
class_name = "LapwingHeadMorphs"

[[targets]]
name = "vrc.v_aa"

[[targets]]
name = "vrc-v-aa"
""";

        AssertInvalidMorphDescriptor(descriptor, "generate the C# property name 'VrcVAa'");
    }

    [Fact]
    public void MorphBindingsGenerator_RejectsPropertyNameCollidingWithClassName()
    {
        const string descriptor = """
type = "acacia.animation3d.morphbinding"
class_name = "JawOpen"

[[targets]]
name = "jaw_open"
""";

        AssertInvalidMorphDescriptor(descriptor, "collides with the generated class name");
    }

    [Fact]
    public void MorphBindingsGenerator_RejectsDuplicateManagedTypes()
    {
        const string descriptor = """
type = "acacia.animation3d.morphbinding"
class_name = "SharedMorphs"
""";

        GeneratorRunResult result = RunMorphGenerator(
            "Lapwing.Game",
            new InMemoryAdditionalText("/tmp/first.acaciadata", descriptor),
            new InMemoryAdditionalText("/tmp/second.acaciadata", descriptor));

        Diagnostic diagnostic = Assert.Single(result.Diagnostics);
        Assert.Equal("ACACIA402", diagnostic.Id);
        string message = diagnostic.GetMessage();
        Assert.Contains("Lapwing.Game.SharedMorphs", message, StringComparison.Ordinal);
        Assert.Contains("first.acaciadata", message, StringComparison.Ordinal);
        Assert.Contains("second.acaciadata", message, StringComparison.Ordinal);
        Assert.Single(result.GeneratedSources);
    }

    [Fact]
    public void MorphBindingsGenerator_ServerBuildWithoutItsPackagesSkipsDescriptors()
    {
        GeneratorRunResult result = RunServerBuildWithoutEngine(
            new MorphBindingsGenerator().AsSourceGenerator(),
            "type = \"acacia.animation3d.morphbinding\"\nclass_name = \"Face\"");

        Assert.Empty(result.GeneratedSources);
        Assert.Empty(result.Diagnostics);
    }

    private static void AssertInvalidMorphDescriptor(string descriptor, string expectedMessage)
    {
        GeneratorRunResult result = RunMorphGenerator(
            "Lapwing.Game",
            new InMemoryAdditionalText("/tmp/Invalid.acaciadata", descriptor));

        Diagnostic diagnostic = Assert.Single(result.Diagnostics);
        Assert.Equal("ACACIA401", diagnostic.Id);
        Assert.Contains(expectedMessage, diagnostic.GetMessage(), StringComparison.Ordinal);
        Assert.Empty(result.GeneratedSources);
    }

    private static GeneratorRunResult RunMorphGenerator(
        string? rootNamespace,
        params InMemoryAdditionalText[] additionalTexts) =>
        RunMorphGenerator(rootNamespace, out _, additionalTexts);

    private static GeneratorRunResult RunMorphGenerator(
        string? rootNamespace,
        out Compilation output,
        params InMemoryAdditionalText[] additionalTexts)
    {
        SyntaxTree tree = CSharpSyntaxTree.ParseText("namespace Test { }");
        CSharpCompilation compilation = CSharpCompilation.Create(
            "MorphBindingsGeneratorTest",
            new[] { tree },
            PlatformReferences(),
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary));

        var globalOptions = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase);
        if (rootNamespace != null)
        {
            globalOptions["build_property.RootNamespace"] = rootNamespace;
        }

        GeneratorDriver driver = CSharpGeneratorDriver.Create(
            new[] { new MorphBindingsGenerator().AsSourceGenerator() },
            additionalTexts,
            (CSharpParseOptions)tree.Options,
            new TestAnalyzerConfigOptionsProvider(globalOptions));
        driver = driver.RunGeneratorsAndUpdateCompilation(compilation, out output, out _);
        return Assert.Single(driver.GetRunResult().Results);
    }

    [Fact]
    public void SharedHelpers_MorphTargetNameWithLineSeparatorCompiles()
    {
        string descriptor = LapwingHeadDescriptor.Replace(
            "vrc.v_ih", "vrc.v" + LineSeparator + "ih", StringComparison.Ordinal);

        GeneratorRunResult result = RunMorphGenerator(
            "Lapwing.Game",
            out Compilation output,
            new InMemoryAdditionalText("/tmp/LapwingHead.acaciadata", descriptor));

        Assert.Empty(result.Diagnostics);
        string source = Assert.Single(result.GeneratedSources).SourceText.ToString();
        Assert.DoesNotContain(LineSeparator, source);
        Assert.DoesNotContain(
            output.GetDiagnostics(TestContext.Current.CancellationToken),
            diagnostic => diagnostic.Severity == DiagnosticSeverity.Error);
    }
}
