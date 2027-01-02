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
                public sealed class CatalogAsset : AcaciaDataAsset { }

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
            out ImmutableArray<Diagnostic> diagnostics
        );

        Assert.DoesNotContain(diagnostics, diagnostic => diagnostic.Severity == DiagnosticSeverity.Error);
        Assert.DoesNotContain(outputCompilation.GetDiagnostics(TestContext.Current.CancellationToken), diagnostic =>
            diagnostic.Severity == DiagnosticSeverity.Error
        );

        string behaviorSource = Assert
            .Single(result.GeneratedSources, source => source.HintName == "GeneratedBehaviorManifest.g.cs")
            .SourceText.ToString();
        using JsonDocument behaviorDocument = JsonDocument.Parse(ExtractGeneratedConstString(behaviorSource, "Json"));
        Dictionary<string, JsonElement> behaviors = behaviorDocument
            .RootElement.GetProperty("behaviors")
            .EnumerateArray()
            .ToDictionary(item => item.GetProperty("fullName").GetString()!);
        Assert.Equal(0u, behaviors["Game.IdentityScript"].GetProperty("callbackMask").GetUInt32());
        Assert.Equal(4u, behaviors["Game.ExactCallbackScript"].GetProperty("callbackMask").GetUInt32());

        string ecsSource = Assert
            .Single(result.GeneratedSources, source => source.HintName == "GeneratedEcsFieldManifest.g.cs")
            .SourceText.ToString();
        using JsonDocument ecsDocument = JsonDocument.Parse(ExtractGeneratedConstString(ecsSource, "Json"));
        JsonElement identityType = Assert.Single(ecsDocument.RootElement.GetProperty("types").EnumerateArray(), item =>
            item.GetProperty("fullName").GetString() == "Game.IdentityScript"
        );
        Assert.False(identityType.TryGetProperty("typeAliases", out _));
        string[] fixedNames = identityType
            .GetProperty("fixedFields")
            .EnumerateArray()
            .Select(field => field.GetProperty("name").GetString()!)
            .ToArray();
        Assert.Contains("Inherited", fixedNames);
        Assert.Contains("Kept", fixedNames);
        Assert.Contains("Ranged", fixedNames);
        Assert.DoesNotContain("Hidden", fixedNames);
        Assert.Empty(ecsDocument.RootElement.GetProperty("referenceTypes").EnumerateArray());

        ulong identityTypeId = XxHash64.Hash(Encoding.UTF8.GetBytes("Game.IdentityScript"));
        string registrationSource = Assert
            .Single(result.GeneratedSources, source => source.HintName == "ScriptRegistration.g.cs")
            .SourceText.ToString();
        Assert.DoesNotContain(
            $"SetScriptExecutionOrder(0x{identityTypeId:X16}UL",
            registrationSource,
            StringComparison.Ordinal
        );
        Assert.DoesNotContain(
            $"SetScriptRequiredComponents(0x{identityTypeId:X16}UL",
            registrationSource,
            StringComparison.Ordinal
        );
        Assert.DoesNotContain(
            $"SetScriptRequiredNativeComponents(0x{identityTypeId:X16}UL",
            registrationSource,
            StringComparison.Ordinal
        );

        string fieldMetadataSource = Assert
            .Single(result.GeneratedSources, source => source.HintName == "FieldMetadata.g.cs")
            .SourceText.ToString();
        Assert.DoesNotContain("new FieldAttributeInfo(\"Range\"", fieldMetadataSource, StringComparison.Ordinal);

        string descriptorSource = Assert
            .Single(result.GeneratedSources, source => source.HintName == "GeneratedDescriptorManifest.g.cs")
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
                public class AcaciaDataAsset { }
            }

            namespace Spoof
            {
                public abstract class AcaciaDataAsset : global::Acacia.Engine.AcaciaDataAsset
                {
                    public int Inherited;
                }
            }

            namespace Game
            {
                public sealed class Ignored : FalseBase.AcaciaDataAsset
                {
                    public int Value;
                }

                [global::Acacia.Engine.ProjectSettings("spoof-settings")]
                public sealed class Imported : Spoof.AcaciaDataAsset
                {
                    [global::Acacia.Engine.SerializeField] internal int Hidden;
                    public int Visible;
                }
            }
            """;

        GeneratorRunResult spoofedResult = RunDataAssetGenerator(
            spoofedCode,
            out Compilation spoofedOutput,
            out ImmutableArray<Diagnostic> spoofedDiagnostics
        );
        Assert.DoesNotContain(spoofedDiagnostics, diagnostic => diagnostic.Severity == DiagnosticSeverity.Error);
        Assert.DoesNotContain(spoofedOutput.GetDiagnostics(TestContext.Current.CancellationToken), diagnostic =>
            diagnostic.Severity == DiagnosticSeverity.Error
        );

        string spoofedManifestSource = Assert
            .Single(spoofedResult.GeneratedSources, source => source.HintName == "DataAssetManifest.g.cs")
            .SourceText.ToString();
        using JsonDocument spoofedDocument = JsonDocument.Parse(
            ExtractGeneratedConstString(spoofedManifestSource, "Json")
        );
        JsonElement type = Assert.Single(spoofedDocument.RootElement.GetProperty("types").EnumerateArray());
        Assert.Equal("Game.Imported", type.GetProperty("fullName").GetString());
        string[] fieldNames = type.GetProperty("fields")
            .EnumerateArray()
            .Select(field => field.GetProperty("name").GetString()!)
            .ToArray();
        Assert.Contains("inherited", fieldNames);
        Assert.Contains("visible", fieldNames);
        Assert.DoesNotContain("Hidden", fieldNames);

        string spoofedRegistration = Assert
            .Single(spoofedResult.GeneratedSources, source => source.HintName == "DataRegistration.g.cs")
            .SourceText.ToString();
        Assert.DoesNotContain("spoof-settings", spoofedRegistration, StringComparison.Ordinal);

        const string exactCode = """
            using Acacia.Engine;

            namespace Game;

            [ProjectSettings("exact-settings")]
            public sealed class ExactData : AcaciaDataAsset
            {
                [SerializeField] internal int Internal;
                public int Public;
            }
            """;
        GeneratorRunResult exactResult = RunDataAssetGenerator(
            exactCode,
            out Compilation exactOutput,
            out ImmutableArray<Diagnostic> exactDiagnostics
        );
        Assert.DoesNotContain(exactDiagnostics, diagnostic => diagnostic.Severity == DiagnosticSeverity.Error);
        Assert.DoesNotContain(exactOutput.GetDiagnostics(TestContext.Current.CancellationToken), diagnostic =>
            diagnostic.Severity == DiagnosticSeverity.Error
        );
        string exactRegistration = Assert
            .Single(exactResult.GeneratedSources, source => source.HintName == "DataRegistration.g.cs")
            .SourceText.ToString();
        Assert.Contains(
            "global::Acacia.Engine.CompilerServices.DataAssetRegistration"
                + ".RegisterProjectSettings<global::Game.ExactData>(\"exact-settings\", \"ExactData\")",
            exactRegistration,
            StringComparison.Ordinal
        );
        Assert.DoesNotContain("ProjectSettings.RegisterGenerated", exactRegistration, StringComparison.Ordinal);
        string exactManifestSource = Assert
            .Single(exactResult.GeneratedSources, source => source.HintName == "DataAssetManifest.g.cs")
            .SourceText.ToString();
        using JsonDocument exactDocument = JsonDocument.Parse(ExtractGeneratedConstString(exactManifestSource, "Json"));
        Assert.Equal(
            new[] { "internal", "public" },
            Assert
                .Single(exactDocument.RootElement.GetProperty("types").EnumerateArray())
                .GetProperty("fields")
                .EnumerateArray()
                .Select(field => field.GetProperty("name").GetString()!)
                .Order(StringComparer.Ordinal)
        );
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

        SyntaxTree tree = CSharpSyntaxTree.ParseText(
            userCode,
            cancellationToken: TestContext.Current.CancellationToken
        );
        MetadataReference[] references = PlatformReferences();
        CSharpCompilation compilation = CSharpCompilation.Create(
            "BehaviourRegistrationGeneratorBehaviorManifestTest",
            new[] { tree },
            references,
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary)
        );

        GeneratorDriver driver = CSharpGeneratorDriver.Create(
            new[] { new BehaviourRegistrationGenerator().AsSourceGenerator() }
        );
        driver = driver.RunGeneratorsAndUpdateCompilation(
            compilation,
            out Compilation outputCompilation,
            out var diagnostics,
            TestContext.Current.CancellationToken
        );

        Assert.DoesNotContain(diagnostics, d => d.Severity == DiagnosticSeverity.Error);
        Assert.DoesNotContain(outputCompilation.GetDiagnostics(TestContext.Current.CancellationToken), d =>
            d.Severity == DiagnosticSeverity.Error
        );

        GeneratorRunResult result = Assert.Single(driver.GetRunResult().Results);
        GeneratedSourceResult manifest = Assert.Single(result.GeneratedSources, s =>
            s.HintName == "GeneratedBehaviorManifest.g.cs"
        );
        string source = ExtractGeneratedConstString(manifest.SourceText.ToString(), "Json");

        Assert.Contains("\"fullName\":\"MyGame.Player\"", source);
        Assert.Contains("\"name\":\"Player\"", source);
        Assert.Contains("\"dimension\":\"general\"", source);
        Assert.Contains("\"fullName\":\"MyGame.Mover2D\"", source);
        Assert.Contains("\"dimension\":\"2d\"", source);
        Assert.Contains("\"fullName\":\"MyGame.Mover3D\"", source);
        Assert.Contains("\"dimension\":\"3d\"", source);
        Assert.Contains("\"fullName\":\"MyGame.Enemy\"", source);
        Assert.Contains("\"name\":\"Enemy\"", source);
        Assert.DoesNotContain("BaseBrain", source);
        string descriptorSource = Assert
            .Single(result.GeneratedSources, s => s.HintName == "GeneratedDescriptorManifest.g.cs")
            .SourceText.ToString();
        using JsonDocument descriptorDocument = JsonDocument.Parse(
            ExtractGeneratedConstString(descriptorSource, "DescriptorManifestJsonLiteral")
        );
        Dictionary<string, string?> dimensions = descriptorDocument
            .RootElement.GetProperty("components")
            .EnumerateArray()
            .ToDictionary(
                item => item.GetProperty("name").GetString()!,
                item => item.GetProperty("dimension").GetString()
            );
        Assert.Equal("any", dimensions["Player"]);
        Assert.Equal("requires2D", dimensions["Mover2D"]);
        Assert.Equal("requires3D", dimensions["Mover3D"]);
    }

    [Fact]
    public void AddComponentMenu_LowersPathOrderAndName()
    {
        const string userCode = """
            using Acacia.Engine;

            namespace MyGame
            {
                [AddComponentMenu("Gameplay/Combat/Health", Order = -10)]
                public class PlayerHealth : AcaciaScript { }
                [AddComponentMenu("Stamina")]
                public class PlayerStamina : AcaciaScript { }
                [HideInAddComponentMenu]
                public class Internal : AcaciaScript { }
                public class Plain : AcaciaScript { }
                public class DerivedHealth : PlayerHealth { }
            }
            """;

        GeneratorRunResult result = RunBehaviourGenerator(
            userCode,
            out Compilation outputCompilation,
            out ImmutableArray<Diagnostic> diagnostics
        );

        Assert.DoesNotContain(diagnostics, d => d.Severity == DiagnosticSeverity.Error);
        Assert.DoesNotContain(outputCompilation.GetDiagnostics(TestContext.Current.CancellationToken), d =>
            d.Severity == DiagnosticSeverity.Error
        );
        Dictionary<string, JsonElement> components = DescriptorComponents(result);

        JsonElement health = components["PlayerHealth"];
        Assert.Equal("Health", health.GetProperty("displayName").GetString());
        Assert.Equal("Gameplay/Combat", health.GetProperty("category").GetProperty("custom").GetString());
        Assert.Equal(-10, health.GetProperty("menuOrder").GetInt32());
        AssertClassification(health, authoring: true, hidden: false);

        JsonElement stamina = components["PlayerStamina"];
        Assert.Equal("Stamina", stamina.GetProperty("displayName").GetString());
        Assert.Equal("scripting", stamina.GetProperty("category").GetString());
        Assert.False(stamina.TryGetProperty("menuOrder", out _));

        // Hidden from the menu, still serialized and visible to scripts.
        JsonElement hidden = components["Internal"];
        Assert.Equal("Internal", hidden.GetProperty("displayName").GetString());
        Assert.Equal("scripting", hidden.GetProperty("category").GetString());
        AssertClassification(hidden, authoring: false, hidden: true);

        JsonElement plain = components["Plain"];
        Assert.Equal("Plain", plain.GetProperty("displayName").GetString());
        Assert.Equal("scripting", plain.GetProperty("category").GetString());
        Assert.False(plain.TryGetProperty("menuOrder", out _));
        AssertClassification(plain, authoring: true, hidden: false);

        // The attribute is not inherited: a subclass is listed by its own name.
        JsonElement derived = components["DerivedHealth"];
        Assert.Equal("DerivedHealth", derived.GetProperty("displayName").GetString());
        Assert.Equal("scripting", derived.GetProperty("category").GetString());
        Assert.False(derived.TryGetProperty("menuOrder", out _));

        static void AssertClassification(JsonElement component, bool authoring, bool hidden)
        {
            JsonElement classification = component.GetProperty("classification");
            Assert.Equal(authoring, classification.GetProperty("authoring").GetBoolean());
            Assert.Equal(hidden, classification.GetProperty("hidden").GetBoolean());
            Assert.False(classification.GetProperty("runtimeOnly").GetBoolean());
            Assert.True(classification.GetProperty("serializable").GetBoolean());
            Assert.True(classification.GetProperty("scriptVisible").GetBoolean());
        }
    }

    [Fact]
    public void HideInAddComponentMenuWithPath_IsCompileError()
    {
        const string userCode = """
            using Acacia.Engine;

            namespace MyGame
            {
                [AddComponentMenu("Gameplay/Health")]
                [HideInAddComponentMenu]
                public class Hidden : AcaciaScript { }
                [AddComponentMenu("Gameplay//Health")]
                public class EmptySegment : AcaciaScript { }
                [AddComponentMenu(" Gameplay/Health")]
                public class Padded : AcaciaScript { }
            }
            """;

        RunBehaviourGenerator(userCode, out _, out ImmutableArray<Diagnostic> diagnostics);

        Diagnostic[] errors = diagnostics.Where(d => d.Id == "ACACIA016").ToArray();
        Assert.Equal(3, errors.Length);
        Assert.All(errors, error => Assert.Equal(DiagnosticSeverity.Error, error.Severity));
        Diagnostic hidden = Assert.Single(errors, error => error.GetMessage().Contains("'MyGame.Hidden'"));
        Assert.Contains("cannot also carry an [AddComponentMenu] path", hidden.GetMessage());
        Assert.Equal(
            "HideInAddComponentMenu",
            hidden
                .Location.SourceTree!.GetText(TestContext.Current.CancellationToken)
                .ToString(hidden.Location.SourceSpan)
        );
        Assert.Contains(
            "every '/'-separated segment must be nonempty",
            Assert.Single(errors, error => error.GetMessage().Contains("'MyGame.EmptySegment'")).GetMessage()
        );
        Assert.Contains(
            "must not start or end with whitespace",
            Assert.Single(errors, error => error.GetMessage().Contains("'MyGame.Padded'")).GetMessage()
        );
    }

    [Fact]
    public void HelpUrlAndIcon_ReachTheDescriptor()
    {
        const string userCode = """
            using Acacia.Engine;

            namespace MyGame
            {
                [HelpUrl("https://docs.example.com/health#top")]
                [Icon("assets/icons/health.png")]
                public class Health : AcaciaScript { }
                public class Plain : AcaciaScript { }
                public class DerivedHealth : Health { }
            }
            """;

        GeneratorRunResult result = RunBehaviourGenerator(
            userCode,
            out Compilation outputCompilation,
            out ImmutableArray<Diagnostic> diagnostics
        );

        Assert.DoesNotContain(diagnostics, d => d.Severity == DiagnosticSeverity.Error);
        Assert.DoesNotContain(outputCompilation.GetDiagnostics(TestContext.Current.CancellationToken), d =>
            d.Severity == DiagnosticSeverity.Error
        );
        Dictionary<string, JsonElement> components = DescriptorComponents(result);
        JsonElement health = components["Health"];
        Assert.Equal("https://docs.example.com/health#top", health.GetProperty("helpUrl").GetString());
        Assert.Equal("assets/icons/health.png", health.GetProperty("icon").GetString());
        Assert.False(components["Plain"].TryGetProperty("helpUrl", out _));
        Assert.Equal(EditorIcons.Script, components["Plain"].GetProperty("icon").GetString());
        // Neither attribute is inherited.
        Assert.False(components["DerivedHealth"].TryGetProperty("helpUrl", out _));
        Assert.Equal(EditorIcons.Script, components["DerivedHealth"].GetProperty("icon").GetString());
    }

    [Fact]
    public void SelectionBase_ReachesTheDescriptor()
    {
        const string userCode = """
            using Acacia.Engine;

            namespace MyGame
            {
                [SelectionBase]
                public class Cart : AcaciaScript { }
                public class Plain : AcaciaScript { }
                public class DerivedCart : Cart { }
            }
            """;

        GeneratorRunResult result = RunBehaviourGenerator(
            userCode,
            out Compilation outputCompilation,
            out ImmutableArray<Diagnostic> diagnostics
        );

        Assert.DoesNotContain(diagnostics, d => d.Severity == DiagnosticSeverity.Error);
        Assert.DoesNotContain(outputCompilation.GetDiagnostics(TestContext.Current.CancellationToken), d =>
            d.Severity == DiagnosticSeverity.Error
        );
        Dictionary<string, JsonElement> components = DescriptorComponents(result);
        Assert.True(components["Cart"].GetProperty("selectionBase").GetBoolean());
        Assert.False(components["Plain"].TryGetProperty("selectionBase", out _));
        // The attribute is not inherited.
        Assert.False(components["DerivedCart"].TryGetProperty("selectionBase", out _));
    }

    [Fact]
    public void Icon_WithNonAssetPath_IsCompileError()
    {
        const string userCode = """
            using Acacia.Engine;

            namespace MyGame
            {
                [Icon("icons/health.png")]
                public class OutsideAssets : AcaciaScript { }
                [Icon("assets/../secret.png")]
                public class Escaping : AcaciaScript { }
                [Icon("assets\\icons\\health.png")]
                public class Backslashes : AcaciaScript { }
                [Icon(" assets/icons/health.png")]
                public class Padded : AcaciaScript { }
                [Icon("assets/icons/health.png")]
                public class Valid : AcaciaScript { }
            }
            """;

        GeneratorRunResult result = RunBehaviourGenerator(userCode, out _, out ImmutableArray<Diagnostic> diagnostics);

        Diagnostic[] errors = diagnostics.Where(d => d.Id == "ACACIA016").ToArray();
        Assert.Equal(4, errors.Length);
        Assert.All(errors, error => Assert.Equal(DiagnosticSeverity.Error, error.Severity));
        Assert.All(errors, error => Assert.Contains("is not a project asset path", error.GetMessage()));
        Assert.Contains("must start with assets/", MessageFor(errors, "OutsideAssets"));
        Assert.Contains("without empty, . or .. segments", MessageFor(errors, "Escaping"));
        Assert.Contains("must use forward slashes", MessageFor(errors, "Backslashes"));
        Assert.Contains("padding or control characters", MessageFor(errors, "Padded"));
        Diagnostic outside = Assert.Single(errors, error => error.GetMessage().Contains("'MyGame.OutsideAssets'"));
        Assert.Equal(
            "Icon(\"icons/health.png\")",
            outside
                .Location.SourceTree!.GetText(TestContext.Current.CancellationToken)
                .ToString(outside.Location.SourceSpan)
        );
        // A rejected icon is left out, so the descriptor stays well formed.
        Dictionary<string, JsonElement> components = DescriptorComponents(result);
        Assert.Equal(EditorIcons.Script, components["OutsideAssets"].GetProperty("icon").GetString());
        Assert.Equal("assets/icons/health.png", components["Valid"].GetProperty("icon").GetString());
    }

    [Fact]
    public void HelpUrl_WithNonHttpUrl_IsCompileError()
    {
        const string userCode = """
            using Acacia.Engine;

            namespace MyGame
            {
                [HelpUrl("docs/health.html")]
                public class Relative : AcaciaScript { }
                [HelpUrl("ftp://docs.example.com/health")]
                public class Ftp : AcaciaScript { }
                [HelpUrl("https:///health")]
                public class NoHost : AcaciaScript { }
                [HelpUrl("https://docs.example.com/my health")]
                public class Spaced : AcaciaScript { }
            }
            """;

        RunBehaviourGenerator(userCode, out _, out ImmutableArray<Diagnostic> diagnostics);

        Diagnostic[] errors = diagnostics.Where(d => d.Id == "ACACIA016").ToArray();
        Assert.Equal(4, errors.Length);
        Assert.All(errors, error => Assert.Equal(DiagnosticSeverity.Error, error.Severity));
        Assert.All(errors, error => Assert.Contains("is not an absolute http:// or https:// URL", error.GetMessage()));
        foreach (string script in new[] { "Relative", "Ftp", "NoHost", "Spaced" })
            Assert.NotNull(MessageFor(errors, script));
    }

    [Fact]
    public void BehaviourAndDataGenerators_EmitExactNarrowIntegerFieldKinds()
    {
        const string source = """
            using System.Collections.Generic;
            using Acacia.Engine;

            namespace MyGame
            {
                public partial class NarrowScript : AcaciaScript
                {
                    public sbyte SignedByte = -5;
                    public short SignedShort = -300;
                    public byte UnsignedByte = 200;
                    public ushort UnsignedShort = 50000;
                    public List<byte> Bytes = new();
                }

                public partial class NarrowData : AcaciaDataAsset
                {
                    public byte Tier;
                }
            }
            """;

        GeneratorRunResult behaviourResult = RunBehaviourGenerator(
            source,
            out _,
            out ImmutableArray<Diagnostic> behaviourDiagnostics
        );
        Assert.DoesNotContain(behaviourDiagnostics, diagnostic => diagnostic.Severity == DiagnosticSeverity.Error);
        Dictionary<string, JsonElement> fields = DescriptorComponents(behaviourResult)["NarrowScript"]
            .GetProperty("fields")
            .EnumerateArray()
            .ToDictionary(f => f.GetProperty("name").GetString()!);
        Assert.Equal("{\"kind\":\"i8\"}", fields["SignedByte"].GetProperty("ty").GetRawText());
        Assert.Equal("{\"kind\":\"i16\"}", fields["SignedShort"].GetProperty("ty").GetRawText());
        Assert.Equal("{\"kind\":\"u8\"}", fields["UnsignedByte"].GetProperty("ty").GetRawText());
        Assert.Equal("{\"kind\":\"u16\"}", fields["UnsignedShort"].GetProperty("ty").GetRawText());
        Assert.Equal(
            "{\"kind\":\"array\",\"element\":{\"kind\":\"u8\"}}",
            fields["Bytes"].GetProperty("ty").GetRawText()
        );

        GeneratorRunResult dataResult = RunDataAssetGenerator(
            source,
            out _,
            out ImmutableArray<Diagnostic> dataDiagnostics
        );
        Assert.DoesNotContain(dataDiagnostics, diagnostic => diagnostic.Severity == DiagnosticSeverity.Error);
        string dataSource = Assert
            .Single(dataResult.GeneratedSources, s => s.HintName == "DataAssetManifest.g.cs")
            .SourceText.ToString();
        using JsonDocument dataManifest = JsonDocument.Parse(ExtractGeneratedConstString(dataSource, "Json"));
        Assert.Equal(0, dataManifest.RootElement.GetProperty("schemaVersion").GetInt32());
        JsonElement tierField = Assert.Single(
            dataManifest.RootElement.GetProperty("types")[0].GetProperty("fields").EnumerateArray()
        );
        Assert.Equal("{\"kind\":\"u8\"}", tierField.GetProperty("type").GetRawText());
    }

    private static string MessageFor(Diagnostic[] errors, string script) =>
        Assert.Single(errors, error => error.GetMessage().Contains($"'MyGame.{script}'")).GetMessage();

    /// <summary>The generated descriptor manifest's components by name.</summary>
    private static Dictionary<string, JsonElement> DescriptorComponents(GeneratorRunResult result)
    {
        string descriptorSource = Assert
            .Single(result.GeneratedSources, s => s.HintName == "GeneratedDescriptorManifest.g.cs")
            .SourceText.ToString();
        using JsonDocument document = JsonDocument.Parse(
            ExtractGeneratedConstString(descriptorSource, "DescriptorManifestJsonLiteral")
        );
        return document
            .RootElement.GetProperty("components")
            .EnumerateArray()
            .ToDictionary(item => item.GetProperty("name").GetString()!, item => item.Clone());
    }
}
