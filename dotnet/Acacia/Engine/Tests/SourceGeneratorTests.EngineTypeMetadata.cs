using System.Reflection;
using System.Text.Json;
using Acacia.Engine.Mathematics;
using Acacia.SourceGenerator;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;
using Xunit;

namespace Acacia.Engine.Tests;

public partial class SourceGeneratorTests
{
    private static void AssertEngineTypeKeysResolveAgainstEngineMetadata()
    {
        (Type Type, string Category)[] engineTypes =
        {
            (typeof(Color), "Color"),
            (typeof(Color32), "Color32"),
            (typeof(Rect), "Rect"),
            (typeof(RangeInt), "RangeInt"),
        };
        Assembly engineAssembly = typeof(AcaciaScript).Assembly;

        FieldInfo categoriesField = typeof(BehaviourRegistrationGenerator).GetField(
            "SerializableEngineCategories",
            BindingFlags.NonPublic | BindingFlags.Static)!;
        Dictionary<string, string> categories = Assert.IsType<Dictionary<string, string>>(
            categoriesField.GetValue(null));
        string[] categoryTypeNames = categories.Keys
            .Cast<string>()
            .Where(name => name.StartsWith("Acacia.", StringComparison.Ordinal))
            .OrderBy(name => name, StringComparer.Ordinal)
            .ToArray();
        string[] metadataTypeNames = engineTypes
            .Select(entry => entry.Type.FullName!)
            .OrderBy(name => name, StringComparer.Ordinal)
            .ToArray();

        Assert.Equal(metadataTypeNames, categoryTypeNames);
        Assert.All(
            engineTypes,
            entry =>
            {
                string typeName = entry.Type.FullName!;
                Assert.NotNull(engineAssembly.GetType(typeName, throwOnError: false));
                Assert.Equal(entry.Category, categories[typeName]);
            });

        string userCode = $$"""
            using Acacia.Engine;

            namespace MyGame
            {
                public partial class EngineMathFields : AcaciaScript
                {
                    public global::{{typeof(Color).FullName}} Tint;
                    public global::{{typeof(Color32).FullName}} PackedTint;
                    public global::{{typeof(Rect).FullName}} Region;
                    public global::{{typeof(RangeInt).FullName}} Indices;
                }
            }
            """;

        SyntaxTree tree = CSharpSyntaxTree.ParseText(userCode);
        CSharpCompilation compilation = CSharpCompilation.Create(
            "BehaviourRegistrationGeneratorEngineTypeMetadataTest",
            new[] { tree },
            PlatformReferences(),
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary).WithAllowUnsafe(true));

        GeneratorDriver driver = CSharpGeneratorDriver.Create(
            new[] { new BehaviourRegistrationGenerator().AsSourceGenerator() });
        driver = driver.RunGeneratorsAndUpdateCompilation(
            compilation,
            out Compilation outputCompilation,
            out var diagnostics);

        Assert.DoesNotContain(diagnostics, diagnostic => diagnostic.Id == "ACACIA003");
        Assert.DoesNotContain(
            outputCompilation.GetDiagnostics(),
            diagnostic => diagnostic.Severity == DiagnosticSeverity.Error);

        GeneratorRunResult result = Assert.Single(driver.GetRunResult().Results);
        string descriptorSource = Assert.Single(
                result.GeneratedSources,
                source => source.HintName == "GeneratedDescriptorManifest.g.cs")
            .SourceText.ToString();
        using JsonDocument descriptorDocument = JsonDocument.Parse(
            ExtractGeneratedVerbatimString(descriptorSource, "DescriptorManifestJson"));
        JsonElement component = Assert.Single(
            descriptorDocument.RootElement.GetProperty("components").EnumerateArray());
        Dictionary<string, JsonElement> fields = component.GetProperty("fields")
            .EnumerateArray()
            .ToDictionary(field => field.GetProperty("name").GetString()!);

        Assert.Equal(metadataTypeNames.Length, fields.Count);
        Assert.Equal(
            new[] { 0.0, 0.0, 0.0, 0.0 },
            fields["Tint"].GetProperty("defaultValue").EnumerateArray()
                .Select(value => value.GetDouble()));
        Assert.Equal(
            new[] { 0.0, 0.0, 0.0, 0.0 },
            fields["PackedTint"].GetProperty("defaultValue").EnumerateArray()
                .Select(value => value.GetDouble()));
    }
}
