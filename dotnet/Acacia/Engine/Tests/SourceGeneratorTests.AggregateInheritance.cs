using System.Collections.Immutable;
using System.Text;
using System.Text.Json;
using Acacia.SourceGenerator;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;
using Microsoft.CodeAnalysis.CSharp.Syntax;
using Microsoft.CodeAnalysis.Diagnostics;
using Microsoft.CodeAnalysis.Text;
using Xunit;

namespace Acacia.Engine.Tests;

public partial class SourceGeneratorTests
{

    [Fact]
    public void BehaviourGenerator_RejectsInvalidAggregateBaseChainsAndHiddenFields()
    {
        const string userCode = """
            using System;
            using Acacia.Engine;

            namespace AggregateHierarchyValidation
            {
                [Serializable]
                public class ConstructorBase
                {
                    public int X;
                    public ConstructorBase() { X = 5; }
                }

                [Serializable]
                public sealed class ConstructorDerived : ConstructorBase
                {
                    public int Y;
                }

                [Serializable]
                public class HiddenBase
                {
                    public int Value;
                }

                [Serializable]
                public sealed class HiddenDerived : HiddenBase
                {
                    public new int Value;
                }

                public class PlainBase
                {
                    public int BaseValue;
                }

                [Serializable]
                public sealed class SerializableDerived : PlainBase
                {
                    public int Own;
                }

                public partial class InvalidHierarchyScript : AcaciaScript
                {
                    public ConstructorDerived ConstructorData = new();
                    public HiddenDerived HiddenData = new();
                    public SerializableDerived PlainData = new();
                }
            }
            """;

        GeneratorRunResult result = RunBehaviourGenerator(
            userCode,
            out _,
            out ImmutableArray<Diagnostic> diagnostics);

        Diagnostic[] aggregateDiagnostics = diagnostics
            .Where(diagnostic => diagnostic.Id == "ACACIA009")
            .OrderBy(diagnostic => diagnostic.GetMessage(), StringComparer.Ordinal)
            .ToArray();
        Assert.Equal(3, aggregateDiagnostics.Length);
        string messages = string.Join("\n", aggregateDiagnostics.Select(
            diagnostic => diagnostic.GetMessage()));
        Assert.Contains("ConstructorBase", messages, StringComparison.Ordinal);
        Assert.Contains("parameterless constructor contains executable code", messages, StringComparison.Ordinal);
        Assert.Contains("HiddenData.Value", messages, StringComparison.Ordinal);
        Assert.Contains("hidden duplicate serialized field name 'Value'", messages, StringComparison.Ordinal);
        Assert.Contains("non-[Serializable] base type 'AggregateHierarchyValidation.PlainBase'", messages, StringComparison.Ordinal);
        Assert.DoesNotContain(diagnostics, diagnostic => diagnostic.Id == "ACACIA002");

        string serializer = Assert.Single(
                result.GeneratedSources,
                source => source.HintName == "ScriptSerializer.g.cs")
            .SourceText.ToString();
        Assert.DoesNotContain("WriteField(writer, \"ConstructorData\"", serializer, StringComparison.Ordinal);
        Assert.DoesNotContain("WriteField(writer, \"HiddenData\"", serializer, StringComparison.Ordinal);
        Assert.DoesNotContain("WriteField(writer, \"PlainData\"", serializer, StringComparison.Ordinal);
    }

    [Fact]
    public void BehaviourGenerator_AcceptsSerializableAggregateBaseChainWithTrivialConstructors()
    {
        const string userCode = """
            using System;
            using Acacia.Engine;

            namespace ValidAggregateHierarchy
            {
                [Serializable]
                public abstract class BaseSettings
                {
                    protected BaseSettings() { }
                    public int BaseValue = 4;
                }

                [Serializable]
                public sealed class Settings : BaseSettings
                {
                    public int OwnValue = 8;
                }

                public partial class ValidHierarchyScript : AcaciaScript
                {
                    public Settings Data = new();
                }
            }
            """;

        GeneratorRunResult result = RunBehaviourGenerator(
            userCode,
            out Compilation outputCompilation,
            out ImmutableArray<Diagnostic> diagnostics);

        Assert.DoesNotContain(diagnostics, diagnostic => diagnostic.Severity == DiagnosticSeverity.Error);
        Assert.DoesNotContain(
            outputCompilation.GetDiagnostics(TestContext.Current.CancellationToken),
            diagnostic => diagnostic.Severity == DiagnosticSeverity.Error);
        string manifestSource = Assert.Single(
                result.GeneratedSources,
                source => source.HintName == "GeneratedEcsFieldManifest.g.cs")
            .SourceText.ToString();
        using JsonDocument document = JsonDocument.Parse(
            ExtractGeneratedConstString(manifestSource, "Json"));
        JsonElement type = Assert.Single(document.RootElement.GetProperty("types").EnumerateArray());
        Assert.Equal(
            new[] { "Data.BaseValue", "Data.OwnValue" },
            type.GetProperty("fixedFields").EnumerateArray()
                .Select(field => field.GetProperty("name").GetString()));
    }

    [Fact]
    public void BehaviourGenerator_RejectsEmptyAggregateRootsAndCollectionRoles()
    {
        const string userCode = """
            using System;
            using Acacia.Engine;

            namespace EmptyAggregates
            {
                [Serializable] public struct EmptyStruct { }
                [Serializable] public sealed class EmptyClass { }

                [Serializable]
                public sealed class ContainsEmpty
                {
                    public int Value;
                    public EmptyStruct Empty;
                }

                public partial class EmptyAggregateScript : AcaciaScript
                {
                    public int Sentinel;
                    public EmptyStruct StructRoot;
                    public EmptyClass ClassRoot = new();
                    public EmptyStruct[] Items = Array.Empty<EmptyStruct>();
                    public ContainsEmpty NestedRoot = new();
                }
            }
            """;

        GeneratorRunResult result = RunBehaviourGenerator(
            userCode,
            out _,
            out ImmutableArray<Diagnostic> diagnostics);

        Diagnostic[] aggregateDiagnostics = diagnostics
            .Where(diagnostic => diagnostic.Id == "ACACIA009")
            .OrderBy(diagnostic => diagnostic.GetMessage(), StringComparer.Ordinal)
            .ToArray();
        Assert.Equal(4, aggregateDiagnostics.Length);
        string messages = string.Join("\n", aggregateDiagnostics.Select(diagnostic => diagnostic.GetMessage()));
        Assert.Contains("ClassRoot", messages, StringComparison.Ordinal);
        Assert.Contains("StructRoot", messages, StringComparison.Ordinal);
        Assert.Contains("Items.element", messages, StringComparison.Ordinal);
        Assert.Contains("NestedRoot.Empty", messages, StringComparison.Ordinal);
        Assert.All(aggregateDiagnostics, diagnostic =>
            Assert.Contains("contains no serialized leaves", diagnostic.GetMessage(), StringComparison.Ordinal));
        Assert.DoesNotContain(diagnostics, diagnostic => diagnostic.Id == "ACACIA002");

        string manifestSource = Assert.Single(
                result.GeneratedSources,
                source => source.HintName == "GeneratedEcsFieldManifest.g.cs")
            .SourceText.ToString();
        using JsonDocument document = JsonDocument.Parse(
            ExtractGeneratedConstString(manifestSource, "Json"));
        JsonElement type = Assert.Single(document.RootElement.GetProperty("types").EnumerateArray());
        Assert.Equal(
            new[] { "Sentinel" },
            type.GetProperty("fixedFields").EnumerateArray()
                .Select(field => field.GetProperty("name").GetString()));
        Assert.Empty(type.GetProperty("dynamicFields").EnumerateArray());
        Assert.Empty(type.GetProperty("aggregateFields").EnumerateArray());
    }

    [Fact]
    public void BehaviourGenerator_ReportsUnsupportedAggregateInitializers()
    {
        const string userCode = """
            using System;
            using System.Collections.Generic;
            using Acacia.Engine;

            namespace AggregateDefaults
            {
                [Serializable]
                public sealed class Settings
                {
                    public Settings() { }
                    public Settings(int value) { Value = value; }
                    public int Value;
                    public int ValueProperty { set => Value = value; }
                }

                [Serializable]
                public struct Pair
                {
                    public Pair(int value) { Value = value; }
                    public int Value;
                }

                public partial class InvalidDefaults : AcaciaScript
                {
                    public Settings Settings = new Settings(3);
                    public Settings PropertyInitializer = new() { ValueProperty = 5 };
                    public List<Pair> Values = new() { new Pair(4) };
                }
            }
            """;

        RunBehaviourGenerator(userCode, out _, out ImmutableArray<Diagnostic> diagnostics);
        Diagnostic[] initializerDiagnostics = diagnostics
            .Where(diagnostic => diagnostic.Id == "ACACIA010")
            .ToArray();
        Assert.Equal(3, initializerDiagnostics.Length);
        Assert.Contains(
            initializerDiagnostics,
            diagnostic => diagnostic.GetMessage().Contains("Settings", StringComparison.Ordinal));
        Assert.Contains(
            initializerDiagnostics,
            diagnostic => diagnostic.GetMessage().Contains("Values", StringComparison.Ordinal));
        Assert.Contains(
            initializerDiagnostics,
            diagnostic => diagnostic.GetMessage().Contains("PropertyInitializer", StringComparison.Ordinal));
    }

    [Fact]
    public void BehaviourGenerator_RejectsRuntimeSubtypeAggregateInitializers()
    {
        const string userCode = """
            using System;
            using Acacia.Engine;

            namespace AggregateSubtypeDefaults
            {
                [Serializable]
                public class BaseSettings
                {
                    public int Value = 3;
                }

                [Serializable]
                public sealed class DerivedSettings : BaseSettings
                {
                    public int Extra = 5;
                }

                [Serializable]
                public sealed class Container
                {
                    public BaseSettings Child = new DerivedSettings();
                }

                public partial class InvalidSubtypeDefaults : AcaciaScript
                {
                    public BaseSettings Root = new DerivedSettings();
                    public Container Nested = new();
                }
            }
            """;

        RunBehaviourGenerator(userCode, out _, out ImmutableArray<Diagnostic> diagnostics);
        Diagnostic[] initializerDiagnostics = diagnostics
            .Where(diagnostic => diagnostic.Id == "ACACIA010")
            .OrderBy(diagnostic => diagnostic.GetMessage(), StringComparer.Ordinal)
            .ToArray();

        Assert.Equal(2, initializerDiagnostics.Length);
        string messages = string.Join("\n", initializerDiagnostics.Select(
            diagnostic => diagnostic.GetMessage()));
        Assert.Contains("Root", messages, StringComparison.Ordinal);
        Assert.Contains("Nested.Child", messages, StringComparison.Ordinal);
        Assert.Contains("DerivedSettings", messages, StringComparison.Ordinal);
        Assert.Contains("BaseSettings", messages, StringComparison.Ordinal);
        Assert.All(initializerDiagnostics, diagnostic =>
            Assert.Contains("exact declared type", diagnostic.GetMessage(), StringComparison.Ordinal));
    }


    private static void AssertAggregateRole(JsonElement field, string layoutName, int expectedTag)
    {
        Assert.Equal(expectedTag, field.GetProperty(
            layoutName == "keyLayout" ? "keyTag" :
            layoutName == "valueLayout" ? "valueTag" : "elementTag").GetInt32());
        JsonElement[] layout = field.GetProperty(layoutName).EnumerateArray().ToArray();
        Assert.Equal(new[] { "X", "Label" }, layout.Select(leaf => leaf.GetProperty("path").GetString()));
        Assert.Equal(new[] { 1, 13 }, layout.Select(leaf => leaf.GetProperty("tag").GetInt32()));
    }

    private static string[] JsonStrings(JsonElement owner, string propertyName)
        => owner.GetProperty(propertyName).EnumerateArray()
            .Select(value => value.GetString()!)
            .ToArray();

    private sealed class TestAnalyzerConfigOptionsProvider : AnalyzerConfigOptionsProvider
    {
        public TestAnalyzerConfigOptionsProvider(Dictionary<string, string> globalOptions)
        {
            GlobalOptions = new TestAnalyzerConfigOptions(globalOptions);
        }

        public override AnalyzerConfigOptions GlobalOptions { get; }

        public override AnalyzerConfigOptions GetOptions(SyntaxTree tree) => GlobalOptions;

        public override AnalyzerConfigOptions GetOptions(AdditionalText textFile) => GlobalOptions;
    }

    private sealed class TestAnalyzerConfigOptions : AnalyzerConfigOptions
    {
        private readonly Dictionary<string, string> _options;

        public TestAnalyzerConfigOptions(Dictionary<string, string> options)
        {
            _options = options;
        }

        public override bool TryGetValue(string key, out string value)
            => _options.TryGetValue(key, out value!);
    }

    private sealed class InMemoryAdditionalText : AdditionalText
    {
        private readonly SourceText _text;

        public InMemoryAdditionalText(string path, string text)
        {
            Path = path;
            _text = SourceText.From(text, Encoding.UTF8);
        }

        public override string Path { get; }

        public override SourceText GetText(CancellationToken cancellationToken = default) => _text;
    }

    private static GeneratorRunResult RunPersistenceGenerator(
        string userCode,
        out Compilation outputCompilation,
        out ImmutableArray<Diagnostic> diagnostics)
    {
        SyntaxTree tree = CSharpSyntaxTree.ParseText(userCode);
        MetadataReference[] references = PlatformReferences();
        CSharpCompilation compilation = CSharpCompilation.Create(
            "PersistenceGeneratorDiagnosticTest",
            new[] { tree },
            references,
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary));

        GeneratorDriver driver = CSharpGeneratorDriver.Create(new PersistenceGenerator());
        driver = driver.RunGeneratorsAndUpdateCompilation(compilation, out outputCompilation, out diagnostics);
        return Assert.Single(driver.GetRunResult().Results);
    }

    private static GeneratorRunResult RunBehaviourGenerator(
        string userCode,
        out Compilation outputCompilation,
        out ImmutableArray<Diagnostic> diagnostics)
    {
        SyntaxTree tree = CSharpSyntaxTree.ParseText(userCode);
        CSharpCompilation compilation = CSharpCompilation.Create(
            "BehaviourRegistrationAggregateTest",
            new[] { tree },
            PlatformReferences(),
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary).WithAllowUnsafe(true));

        GeneratorDriver driver = CSharpGeneratorDriver.Create(
            new[] { new BehaviourRegistrationGenerator().AsSourceGenerator() });
        driver = driver.RunGeneratorsAndUpdateCompilation(
            compilation,
            out outputCompilation,
            out diagnostics);
        return Assert.Single(driver.GetRunResult().Results);
    }

    private static GeneratorRunResult RunDataAssetGenerator(
        string userCode,
        out Compilation outputCompilation,
        out ImmutableArray<Diagnostic> diagnostics)
    {
        SyntaxTree tree = CSharpSyntaxTree.ParseText(userCode);
        CSharpCompilation compilation = CSharpCompilation.Create(
            "DataAssetGeneratorIdentityTest",
            new[] { tree },
            PlatformReferences(),
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary));

        GeneratorDriver driver = CSharpGeneratorDriver.Create(
            new[] { new DataAssetGenerator().AsSourceGenerator() });
        driver = driver.RunGeneratorsAndUpdateCompilation(
            compilation,
            out outputCompilation,
            out diagnostics);
        return Assert.Single(driver.GetRunResult().Results);
    }

    private static GeneratorRunResult RunNetworkingGenerator(
        string userCode,
        out Compilation outputCompilation,
        out ImmutableArray<Diagnostic> diagnostics,
        params MetadataReference[] extraReferences)
    {
        SyntaxTree tree = CSharpSyntaxTree.ParseText(userCode);
        MetadataReference[] references = PlatformReferences().Concat(extraReferences).ToArray();
        CSharpCompilation compilation = CSharpCompilation.Create(
            "NetworkingGeneratorDiagnosticTest",
            new[] { tree },
            references,
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary, allowUnsafe: true));

        GeneratorDriver driver = CSharpGeneratorDriver.Create(new NetworkingGenerator());
        driver = driver.RunGeneratorsAndUpdateCompilation(compilation, out outputCompilation, out diagnostics);
        return Assert.Single(driver.GetRunResult().Results);
    }

    private static MetadataReference[] PlatformReferences()
    {
        string? trustedPlatformAssemblies = (string?)AppContext.GetData("TRUSTED_PLATFORM_ASSEMBLIES");
        Assert.False(string.IsNullOrWhiteSpace(trustedPlatformAssemblies));

        List<MetadataReference> references = trustedPlatformAssemblies
            .Split(Path.PathSeparator)
            .Select(path => MetadataReference.CreateFromFile(path))
            .ToList<MetadataReference>();
        references.Add(MetadataReference.CreateFromFile(typeof(InputAction).Assembly.Location));
        return references.ToArray();
    }

    private static string ReferenceDescriptorJson(
        string declaredType,
        params string[] implementers)
    {
        string entries = string.Join(
            ",",
            implementers.Select(fullName =>
                $"{{\"full_name\":\"{fullName}\",\"type_id\":{XxHash64.Hash(Encoding.UTF8.GetBytes(fullName))}}}"));
        return $"{{\"kind\":\"reference\",\"contract\":{{\"declared_type\":\"{declaredType}\",\"implementers\":[{entries}]}}}}";
    }

    private static string ExtractGeneratedPropertyString(string source, string propertyName)
    {
        PropertyDeclarationSyntax property = CSharpSyntaxTree.ParseText(source)
            .GetRoot()
            .DescendantNodes()
            .OfType<PropertyDeclarationSyntax>()
            .Single(candidate => candidate.Identifier.ValueText == propertyName);
        LiteralExpressionSyntax literal = Assert.IsType<LiteralExpressionSyntax>(
            property.ExpressionBody?.Expression);
        return Assert.IsType<string>(literal.Token.Value);
    }

    internal static string ExtractGeneratedConstString(string source, string fieldName)
    {
        VariableDeclaratorSyntax field = CSharpSyntaxTree.ParseText(source)
            .GetRoot()
            .DescendantNodes()
            .OfType<VariableDeclaratorSyntax>()
            .Single(candidate => candidate.Identifier.ValueText == fieldName);
        LiteralExpressionSyntax literal = Assert.IsType<LiteralExpressionSyntax>(
            field.Initializer?.Value);
        return Assert.IsType<string>(literal.Token.Value);
    }

    // BCL references only, with every real Acacia.* assembly filtered out so a
    // test can supply its OWN minimal "Acacia.Engine" (with a single unambiguous
    // AcaciaScript) as an emitted image reference. Ambiguous AcaciaScript
    // definitions would make Compilation.GetTypeByMetadataName return null.
    private static List<MetadataReference> CoreReferencesWithoutEngine()
    {
        string? trustedPlatformAssemblies = (string?)AppContext.GetData("TRUSTED_PLATFORM_ASSEMBLIES");
        Assert.False(string.IsNullOrWhiteSpace(trustedPlatformAssemblies));

        return trustedPlatformAssemblies!
            .Split(Path.PathSeparator)
            .Where(path => !Path.GetFileName(path).StartsWith("Acacia.", StringComparison.Ordinal))
            .Select(path => (MetadataReference)MetadataReference.CreateFromFile(path))
            .ToList();
    }

    // A minimal stand-in for Acacia.Engine that defines exactly one public
    // AcaciaScript base. Assembly name is "Acacia.Engine" so the generator's
    // referenced-assembly scan recognizes game/script assemblies that reference it.
    private static MetadataReference FakeEngineReference() => CompileReference(
        "Acacia.Engine",
        """
        namespace Acacia.Engine
        {
            public abstract class AcaciaScript { }
        }
        """);

    private static MetadataReference CompileReference(
        string assemblyName,
        string source,
        params MetadataReference[] extraReferences)
    {
        SyntaxTree tree = CSharpSyntaxTree.ParseText(source);
        List<MetadataReference> references = CoreReferencesWithoutEngine();
        references.AddRange(extraReferences);
        CSharpCompilation compilation = CSharpCompilation.Create(
            assemblyName,
            new[] { tree },
            references,
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary));

        using MemoryStream stream = new MemoryStream();
        Microsoft.CodeAnalysis.Emit.EmitResult emit = compilation.Emit(stream);
        Assert.True(
            emit.Success,
            string.Join(Environment.NewLine, emit.Diagnostics.Select(d => d.ToString())));
        stream.Seek(0, SeekOrigin.Begin);
        return MetadataReference.CreateFromStream(stream);
    }
}
