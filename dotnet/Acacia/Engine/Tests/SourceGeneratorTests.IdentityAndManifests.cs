using System.Collections.Immutable;
using System.Text;
using System.Text.Json;
using Acacia.SourceGenerator;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;
using Xunit;

namespace Acacia.Engine.Tests;

public partial class SourceGeneratorTests
{

    [Fact]
    public void BehaviourRegistrationGenerator_RequiresExactEngineAndSystemIdentities()
    {
        const string userCode = """
            using System;
            using Acacia.Engine;

            namespace Acacia.Engine
            {
                [AttributeUsage(AttributeTargets.Class)]
                public sealed class ExecutionOrderAttribute : Attribute
                {
                    public ExecutionOrderAttribute(int order) { }
                }

                [AttributeUsage(AttributeTargets.Class, AllowMultiple = true)]
                public sealed class RequireComponentAttribute : Attribute
                {
                    public RequireComponentAttribute(Type componentType) { }
                }

                [AttributeUsage(AttributeTargets.Field)]
                public sealed class SerializeFieldAttribute : Attribute { }

                [AttributeUsage(AttributeTargets.Field)]
                public sealed class ReferenceAttribute : Attribute { }

                [AttributeUsage(AttributeTargets.Field)]
                public sealed class RangeAttribute : Attribute
                {
                    public RangeAttribute(float min, float max) { }
                }

                [AttributeUsage(AttributeTargets.Class)]
                public sealed class AssetCatalogTypeAttribute : Attribute
                {
                    public AssetCatalogTypeAttribute(string key) { }
                }
            }

            namespace Spoof
            {
                [AttributeUsage(AttributeTargets.Field)]
                public sealed class NonSerializedAttribute : Attribute { }

                public interface IUpdate
                {
                    void Update();
                }

                public abstract class AcaciaScript : global::Acacia.Engine.AcaciaScript
                {
                    public int Inherited;
                }
            }

            namespace Game
            {
                public interface IContract { }

                [Serializable]
                public sealed class Contract : IContract { }

                [AssetCatalogType("spoof-catalog")]
                public sealed class CatalogAsset : Asset { }

                [ExecutionOrder(99)]
                [RequireComponent(typeof(Transform3D))]
                public partial class IdentityScript : Spoof.AcaciaScript, Spoof.IUpdate
                {
                    [SerializeField] private int Hidden;
                    [Spoof.NonSerialized] public int Kept;
                    [Range(1, 2)] public int Ranged;
                    [Reference] private IContract? Contract;
                    public AssetRef<CatalogAsset> Catalog;

                    public void Update() { }
                }

                public partial class ExactCallbackScript : global::Acacia.Engine.AcaciaScript,
                    global::Acacia.Engine.IUpdate
                {
                    public void Update() { }
                }
            }
            """;

        GeneratorRunResult result = RunBehaviourGenerator(
            userCode,
            out Compilation outputCompilation,
            out ImmutableArray<Diagnostic> diagnostics);

        Assert.DoesNotContain(diagnostics, diagnostic => diagnostic.Severity == DiagnosticSeverity.Error);
        Assert.DoesNotContain(
            outputCompilation.GetDiagnostics(),
            diagnostic => diagnostic.Severity == DiagnosticSeverity.Error);

        string behaviorSource = Assert.Single(
                result.GeneratedSources,
                source => source.HintName == "GeneratedBehaviorManifest.g.cs")
            .SourceText.ToString();
        using JsonDocument behaviorDocument = JsonDocument.Parse(
            ExtractGeneratedConstString(behaviorSource, "Json"));
        Dictionary<string, JsonElement> behaviors = behaviorDocument.RootElement
            .GetProperty("behaviors")
            .EnumerateArray()
            .ToDictionary(item => item.GetProperty("fullName").GetString()!);
        Assert.Equal(0, behaviors["Game.IdentityScript"].GetProperty("callbackMask").GetUInt16());
        Assert.Equal(4, behaviors["Game.ExactCallbackScript"].GetProperty("callbackMask").GetUInt16());

        string ecsSource = Assert.Single(
                result.GeneratedSources,
                source => source.HintName == "GeneratedEcsFieldManifest.g.cs")
            .SourceText.ToString();
        using JsonDocument ecsDocument = JsonDocument.Parse(
            ExtractGeneratedConstString(ecsSource, "Json"));
        JsonElement identityType = Assert.Single(
            ecsDocument.RootElement.GetProperty("types").EnumerateArray(),
            item => item.GetProperty("fullName").GetString() == "Game.IdentityScript");
        Assert.False(identityType.TryGetProperty("typeAliases", out _));
        string[] fixedNames = identityType.GetProperty("fixedFields")
            .EnumerateArray()
            .Select(field => field.GetProperty("name").GetString()!)
            .ToArray();
        Assert.Contains("Inherited", fixedNames);
        Assert.Contains("Kept", fixedNames);
        Assert.Contains("Ranged", fixedNames);
        Assert.DoesNotContain("Hidden", fixedNames);
        Assert.Empty(ecsDocument.RootElement.GetProperty("referenceTypes").EnumerateArray());

        ulong identityTypeId = XxHash64.Hash(Encoding.UTF8.GetBytes("Game.IdentityScript"));
        string registrationSource = Assert.Single(
                result.GeneratedSources,
                source => source.HintName == "ScriptRegistration.g.cs")
            .SourceText.ToString();
        Assert.DoesNotContain(
            $"SetScriptExecutionOrder(0x{identityTypeId:X16}UL",
            registrationSource,
            StringComparison.Ordinal);
        Assert.DoesNotContain(
            $"SetScriptRequiredComponents(0x{identityTypeId:X16}UL",
            registrationSource,
            StringComparison.Ordinal);

        string fieldMetadataSource = Assert.Single(
                result.GeneratedSources,
                source => source.HintName == "FieldMetadata.g.cs")
            .SourceText.ToString();
        Assert.DoesNotContain("new FieldAttributeInfo(\"Range\"", fieldMetadataSource, StringComparison.Ordinal);

        string descriptorSource = Assert.Single(
                result.GeneratedSources,
                source => source.HintName == "GeneratedDescriptorManifest.g.cs")
            .SourceText.ToString();
        Assert.DoesNotContain("spoof-catalog", descriptorSource, StringComparison.Ordinal);
    }

    [Fact]
    public void DataAssetGenerator_RequiresExactEngineIdentities()
    {
        const string spoofedCode = """
            using System;

            namespace Acacia.Engine
            {
                [AttributeUsage(AttributeTargets.Field)]
                public sealed class SerializeFieldAttribute : Attribute { }

                [AttributeUsage(AttributeTargets.Class)]
                public sealed class ProjectSettingsAttribute : Attribute
                {
                    public ProjectSettingsAttribute(string name) { }
                }
            }

            namespace FalseBase
            {
                public class AcaciaData { }
            }

            namespace Spoof
            {
                public abstract class AcaciaData : global::Acacia.Engine.AcaciaData
                {
                    public int Inherited;
                }
            }

            namespace Game
            {
                public sealed class Ignored : FalseBase.AcaciaData
                {
                    public int Value;
                }

                [global::Acacia.Engine.ProjectSettings("spoof-settings")]
                public sealed class Imported : Spoof.AcaciaData
                {
                    [global::Acacia.Engine.SerializeField] internal int Hidden;
                    public int Visible;
                }
            }
            """;

        GeneratorRunResult spoofedResult = RunDataAssetGenerator(
            spoofedCode,
            out Compilation spoofedOutput,
            out ImmutableArray<Diagnostic> spoofedDiagnostics);
        Assert.DoesNotContain(
            spoofedDiagnostics,
            diagnostic => diagnostic.Severity == DiagnosticSeverity.Error);
        Assert.DoesNotContain(
            spoofedOutput.GetDiagnostics(),
            diagnostic => diagnostic.Severity == DiagnosticSeverity.Error);

        string spoofedManifestSource = Assert.Single(
                spoofedResult.GeneratedSources,
                source => source.HintName == "DataAssetManifest.g.cs")
            .SourceText.ToString();
        using JsonDocument spoofedDocument = JsonDocument.Parse(
            ExtractGeneratedConstString(spoofedManifestSource, "Json"));
        JsonElement type = Assert.Single(spoofedDocument.RootElement.GetProperty("types").EnumerateArray());
        Assert.Equal("Game.Imported", type.GetProperty("fullName").GetString());
        string[] fieldNames = type.GetProperty("fields")
            .EnumerateArray()
            .Select(field => field.GetProperty("name").GetString()!)
            .ToArray();
        Assert.Contains("Inherited", fieldNames);
        Assert.Contains("Visible", fieldNames);
        Assert.DoesNotContain("Hidden", fieldNames);

        string spoofedRegistration = Assert.Single(
                spoofedResult.GeneratedSources,
                source => source.HintName == "DataRegistration.g.cs")
            .SourceText.ToString();
        Assert.DoesNotContain("spoof-settings", spoofedRegistration, StringComparison.Ordinal);

        const string exactCode = """
            using Acacia.Engine;

            namespace Game;

            [ProjectSettings("exact-settings")]
            public sealed class ExactData : AcaciaData
            {
                [SerializeField] internal int Internal;
                public int Public;
            }
            """;
        GeneratorRunResult exactResult = RunDataAssetGenerator(
            exactCode,
            out Compilation exactOutput,
            out ImmutableArray<Diagnostic> exactDiagnostics);
        Assert.DoesNotContain(
            exactDiagnostics,
            diagnostic => diagnostic.Severity == DiagnosticSeverity.Error);
        Assert.DoesNotContain(
            exactOutput.GetDiagnostics(),
            diagnostic => diagnostic.Severity == DiagnosticSeverity.Error);
        string exactRegistration = Assert.Single(
                exactResult.GeneratedSources,
                source => source.HintName == "DataRegistration.g.cs")
            .SourceText.ToString();
        Assert.Contains("exact-settings", exactRegistration, StringComparison.Ordinal);
        Assert.Contains("Internal", exactRegistration, StringComparison.Ordinal);
        Assert.Contains("Public", exactRegistration, StringComparison.Ordinal);
    }

    [Fact]
    public void BehaviourRegistrationGenerator_EmitsBehaviorManifest_ForAllConcreteScripts()
    {
        const string userCode = """
            using Acacia.Engine;

            namespace MyGame
            {
                public class Player : AcaciaScript { }
                public class Mover2D : AcaciaScript2D { }
                public class Mover3D : AcaciaScript3D { }
                public sealed class Enemy : AcaciaScript, IUpdate
                {
                    public void Update() {}
                }
                public abstract class BaseBrain : AcaciaScript { }
            }
            """;

        SyntaxTree tree = CSharpSyntaxTree.ParseText(userCode);
        MetadataReference[] references = PlatformReferences();
        CSharpCompilation compilation = CSharpCompilation.Create(
            "BehaviourRegistrationGeneratorBehaviorManifestTest",
            new[] { tree },
            references,
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary));

        GeneratorDriver driver = CSharpGeneratorDriver.Create(
            new[] { new BehaviourRegistrationGenerator().AsSourceGenerator() });
        driver = driver.RunGeneratorsAndUpdateCompilation(compilation, out Compilation outputCompilation, out var diagnostics);

        Assert.DoesNotContain(diagnostics, d => d.Severity == DiagnosticSeverity.Error);
        Assert.DoesNotContain(outputCompilation.GetDiagnostics(), d => d.Severity == DiagnosticSeverity.Error);

        GeneratorRunResult result = Assert.Single(driver.GetRunResult().Results);
        GeneratedSourceResult manifest = Assert.Single(
            result.GeneratedSources,
            s => s.HintName == "GeneratedBehaviorManifest.g.cs");
        string source = manifest.SourceText.ToString();

        Assert.Contains("\"\"schemaVersion\"\":1", source);
        Assert.Contains("\"\"fullName\"\":\"\"MyGame.Player\"\"", source);
        Assert.Contains("\"\"name\"\":\"\"Player\"\"", source);
        Assert.Contains("\"\"dimension\"\":\"\"general\"\"", source);
        Assert.Contains("\"\"fullName\"\":\"\"MyGame.Mover2D\"\"", source);
        Assert.Contains("\"\"dimension\"\":\"\"2d\"\"", source);
        Assert.Contains("\"\"fullName\"\":\"\"MyGame.Mover3D\"\"", source);
        Assert.Contains("\"\"dimension\"\":\"\"3d\"\"", source);
        Assert.Contains("\"\"fullName\"\":\"\"MyGame.Enemy\"\"", source);
        Assert.Contains("\"\"name\"\":\"\"Enemy\"\"", source);
        Assert.DoesNotContain("BaseBrain", source);
        string descriptorSource = Assert.Single(
            result.GeneratedSources,
            s => s.HintName == "GeneratedDescriptorManifest.g.cs").SourceText.ToString();
        using JsonDocument descriptorDocument = JsonDocument.Parse(
            ExtractGeneratedConstString(descriptorSource, "DescriptorManifestJsonLiteral"));
        Dictionary<string, string?> dimensions = descriptorDocument.RootElement
            .GetProperty("components").EnumerateArray()
            .ToDictionary(item => item.GetProperty("name").GetString()!,
                item => item.GetProperty("dimension").GetString());
        Assert.Equal("any", dimensions["Player"]);
        Assert.Equal("requires2D", dimensions["Mover2D"]);
        Assert.Equal("requires3D", dimensions["Mover3D"]);
    }
}
