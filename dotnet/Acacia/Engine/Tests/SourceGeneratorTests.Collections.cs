using System.Text.Json;
using Acacia.SourceGenerator;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;
using Xunit;

namespace Acacia.Engine.Tests;

public partial class SourceGeneratorTests
{
    [Fact]
    public void BehaviourRegistrationGenerator_WovenDictionaryAndHashSet_EmitCanonicalMetadataAndDefaults()
    {
        const string userCode = """
            #nullable enable
            using System;
            using System.Collections.Generic;
            using System.Numerics;
            using Acacia.Engine;
            using Acacia.Engine.Rendering3D;

            namespace MyGame
            {
                public enum Mode : ushort
                {
                    First = 1,
                    Second = 2,
                }

                public abstract partial class OtherScript : AcaciaScript
                {
                }

                public partial class NativeCollections : AcaciaScript
                {
                    public Dictionary<string, int>? NullDictionary;
                    public Dictionary<string, int>? DefaultDictionary = default;
                    public Dictionary<string, int> EmptyDictionary = new();
                    [SerializeField] private Dictionary<string, int> _scores = new()
                    {
                        { "beta", 2 },
                        { "alpha", 1 },
                    };
                    public Dictionary<int, Node?> Nodes = new() { { 7, null } };
                    public Dictionary<string, Camera3D?> Cameras = new() { { "main", null } };
                    public Dictionary<string, int> OrdinalDictionary = new(StringComparer.Ordinal)
                    {
                        { "key", 4 },
                    };
                    public Dictionary<string, int> NullComparerDictionary = new(comparer: null)
                    {
                        { "key", 5 },
                    };
                    public Dictionary<string, int> IndexOverwrite = new()
                    {
                        ["key"] = 1,
                        ["key"] = 2,
                    };
                    public HashSet<int>? NullSet;
                    public HashSet<int>? DefaultSet = default;
                    public HashSet<int> EmptySet = new();
                    public HashSet<int> DeduplicatedSet = new() { 3, 3, 2 };
                    [SerializeField] private HashSet<Mode> _modes = new() { Mode.Second, Mode.First };
                    public HashSet<OtherScript?> Scripts = new() { null };
                    public HashSet<string> DefaultComparerSet = new(EqualityComparer<string>.Default)
                    {
                        "value",
                    };
                    public HashSet<int> DefaultLiteralComparerSet = new(comparer: default)
                    {
                        6,
                    };
                    public Vector2[] Points = { new Vector2(1.0f, 2.0f) };
                    public List<Vector3> Path = new()
                    {
                        new Vector3(3.0f, 4.0f, 5.0f),
                    };
                    public Dictionary<Vector4, Quaternion> Rotations = new()
                    {
                        [new Vector4(1.0f, 2.0f, 3.0f, 4.0f)] = Quaternion.Identity,
                    };
                    public Dictionary<Vector2, int> SignedZeroIndexOverwrite = new()
                    {
                        [new Vector2(-0.0f, 1.0f)] = 1,
                        [new Vector2(+0.0f, 1.0f)] = 2,
                    };
                    public HashSet<Quaternion> Orientations = new()
                    {
                        Quaternion.Identity,
                    };
                    public HashSet<Vector2> SignedZeroSet = new()
                    {
                        new Vector2(-0.0f, 1.0f),
                        new Vector2(+0.0f, 1.0f),
                    };
                    public List<Vector3> OverloadPath = new()
                    {
                        new Vector3(new Vector2(1.0f, 2.0f), 3.0f),
                    };
                    public Vector4[] OverloadVectors =
                    {
                        new Vector4(new Vector3(1.0f, 2.0f, 3.0f), 4.0f),
                        new Vector4(new Vector2(5.0f, 6.0f), 7.0f, 8.0f),
                    };
                    public List<Quaternion> OverloadQuaternions = new()
                    {
                        new Quaternion(new Vector3(1.0f, 2.0f, 3.0f), 4.0f),
                    };
                }
            }
            """;

        SyntaxTree tree = CSharpSyntaxTree.ParseText(
            userCode,
            cancellationToken: TestContext.Current.CancellationToken
        );
        CSharpCompilation compilation = CSharpCompilation.Create(
            "BehaviourRegistrationGeneratorNativeHashCollectionsTest",
            new[] { tree },
            PlatformReferences(),
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary).WithAllowUnsafe(true)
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

        Assert.DoesNotContain(diagnostics, diagnostic => diagnostic.Severity == DiagnosticSeverity.Error);
        Assert.DoesNotContain(outputCompilation.GetDiagnostics(TestContext.Current.CancellationToken), diagnostic =>
            diagnostic.Severity == DiagnosticSeverity.Error
        );

        GeneratorRunResult result = Assert.Single(driver.GetRunResult().Results);
        string ecsManifestSource = Assert
            .Single(result.GeneratedSources, source => source.HintName == "GeneratedEcsFieldManifest.g.cs")
            .SourceText.ToString();
        string ecsManifest = ExtractGeneratedConstString(ecsManifestSource, "Json");
        Assert.Contains(
            "\"name\":\"NullDictionary\",\"kind\":3,\"elementTag\":0,\"keyTag\":13,\"valueTag\":1,\"replicated\":false,"
                + "\"predict\":false,\"interpolate\":false,\"hasInitializer\":false,\"defaultValue\":null",
            ecsManifest
        );
        Assert.Contains(
            "\"name\":\"DefaultDictionary\",\"kind\":3,\"elementTag\":0,\"keyTag\":13,\"valueTag\":1,\"replicated\":"
                + "false,\"predict\":false,\"interpolate\":false,\"hasInitializer\":true,\"defaultValue\":null",
            ecsManifest
        );
        Assert.Contains(
            "\"name\":\"EmptyDictionary\",\"kind\":3,\"elementTag\":0,\"keyTag\":13,\"valueTag\":1,\"replicated\":"
                + "false,\"predict\":false,\"interpolate\":false,\"hasInitializer\":true,\"defaultValue\":[]",
            ecsManifest
        );
        Assert.Contains(
            "\"name\":\"_scores\",\"kind\":3,\"elementTag\":0,\"keyTag\":13,\"valueTag\":1,\"replicated\":false,\""
                + "predict\":false,\"interpolate\":false,\"hasInitializer\":true,\"defaultValue\":[[\"beta\",2],[\""
                + "alpha\",1]]",
            ecsManifest
        );
        Assert.Contains("\"name\":\"Nodes\",\"kind\":3,\"elementTag\":0,\"keyTag\":1,\"valueTag\":18", ecsManifest);
        Assert.Contains("\"name\":\"Cameras\",\"kind\":3,\"elementTag\":0,\"keyTag\":13,\"valueTag\":18", ecsManifest);
        Assert.Contains(
            "\"name\":\"OrdinalDictionary\",\"kind\":3,\"elementTag\":0,\"keyTag\":13,\"valueTag\":1,\"replicated\":"
                + "false,\"predict\":false,\"interpolate\":false,\"hasInitializer\":true,\"defaultValue\":[[\"key\","
                + "4]]",
            ecsManifest
        );
        Assert.Contains(
            "\"name\":\"NullComparerDictionary\",\"kind\":3,\"elementTag\":0,\"keyTag\":13,\"valueTag\":1,\""
                + "replicated\":false,\"predict\":false,\"interpolate\":false,\"hasInitializer\":true,\"defaultValue\":"
                + "[[\"key\",5]]",
            ecsManifest
        );
        Assert.Contains(
            "\"name\":\"IndexOverwrite\",\"kind\":3,\"elementTag\":0,\"keyTag\":13,\"valueTag\":1,\"replicated\":false,"
                + "\"predict\":false,\"interpolate\":false,\"hasInitializer\":true,\"defaultValue\":[[\"key\",2]]",
            ecsManifest
        );
        Assert.Contains(
            "\"name\":\"NullSet\",\"kind\":4,\"elementTag\":1,\"keyTag\":0,\"valueTag\":0,\"replicated\":false,\""
                + "predict\":false,\"interpolate\":false,\"hasInitializer\":false,\"defaultValue\":null",
            ecsManifest
        );
        Assert.Contains(
            "\"name\":\"DefaultSet\",\"kind\":4,\"elementTag\":1,\"keyTag\":0,\"valueTag\":0,\"replicated\":false,\""
                + "predict\":false,\"interpolate\":false,\"hasInitializer\":true,\"defaultValue\":null",
            ecsManifest
        );
        Assert.Contains(
            "\"name\":\"EmptySet\",\"kind\":4,\"elementTag\":1,\"keyTag\":0,\"valueTag\":0,\"replicated\":false,\""
                + "predict\":false,\"interpolate\":false,\"hasInitializer\":true,\"defaultValue\":[]",
            ecsManifest
        );
        Assert.Contains(
            "\"name\":\"DeduplicatedSet\",\"kind\":4,\"elementTag\":1,\"keyTag\":0,\"valueTag\":0,\"replicated\":false,"
                + "\"predict\":false,\"interpolate\":false,\"hasInitializer\":true,\"defaultValue\":[3,2]",
            ecsManifest
        );
        Assert.Contains(
            "\"name\":\"_modes\",\"kind\":4,\"elementTag\":15,\"keyTag\":0,\"valueTag\":0,\"replicated\":false,\""
                + "predict\":false,\"interpolate\":false,\"hasInitializer\":true,\"defaultValue\":[2,1]",
            ecsManifest
        );
        Assert.Contains("\"name\":\"Scripts\",\"kind\":4,\"elementTag\":18,\"keyTag\":0,\"valueTag\":0", ecsManifest);
        Assert.Contains(
            "\"name\":\"DefaultComparerSet\",\"kind\":4,\"elementTag\":13,\"keyTag\":0,\"valueTag\":0,\"replicated\":"
                + "false,\"predict\":false,\"interpolate\":false,\"hasInitializer\":true,\"defaultValue\":[\"value\"]",
            ecsManifest
        );
        Assert.Contains(
            "\"name\":\"DefaultLiteralComparerSet\",\"kind\":4,\"elementTag\":1,\"keyTag\":0,\"valueTag\":0,\""
                + "replicated\":false,\"predict\":false,\"interpolate\":false,\"hasInitializer\":true,\"defaultValue\":"
                + "[6]",
            ecsManifest
        );
        Assert.Contains("\"name\":\"Points\",\"kind\":1,\"elementTag\":8,\"keyTag\":0,\"valueTag\":0", ecsManifest);
        Assert.Contains("\"name\":\"Path\",\"kind\":2,\"elementTag\":9,\"keyTag\":0,\"valueTag\":0", ecsManifest);
        Assert.Contains(
            "\"name\":\"Rotations\",\"kind\":3,\"elementTag\":0,\"keyTag\":10,\"valueTag\":11",
            ecsManifest
        );
        Assert.Contains(
            "\"name\":\"SignedZeroIndexOverwrite\",\"kind\":3,\"elementTag\":0,\"keyTag\":8,\"valueTag\":1",
            ecsManifest
        );
        Assert.Contains(
            "\"name\":\"Orientations\",\"kind\":4,\"elementTag\":11,\"keyTag\":0,\"valueTag\":0",
            ecsManifest
        );
        Assert.Contains(
            "\"name\":\"SignedZeroSet\",\"kind\":4,\"elementTag\":8,\"keyTag\":0,\"valueTag\":0",
            ecsManifest
        );
        Assert.Contains(
            "\"name\":\"OverloadPath\",\"kind\":2,\"elementTag\":9,\"keyTag\":0,\"valueTag\":0",
            ecsManifest
        );
        Assert.Contains(
            "\"name\":\"OverloadVectors\",\"kind\":1,\"elementTag\":10,\"keyTag\":0,\"valueTag\":0",
            ecsManifest
        );
        Assert.Contains(
            "\"name\":\"OverloadQuaternions\",\"kind\":2,\"elementTag\":11,\"keyTag\":0,\"valueTag\":0",
            ecsManifest
        );

        using var ecsDocument = JsonDocument.Parse(ecsManifest);
        JsonElement ecsType = Assert.Single(ecsDocument.RootElement.GetProperty("types").EnumerateArray());
        Dictionary<string, JsonElement> dynamicFields = ecsType
            .GetProperty("dynamicFields")
            .EnumerateArray()
            .ToDictionary(field => field.GetProperty("name").GetString()!);
        Assert.Equal(2, dynamicFields["Points"].GetProperty("defaultValue")[0].GetArrayLength());
        Assert.Equal(3, dynamicFields["Path"].GetProperty("defaultValue")[0].GetArrayLength());
        Assert.Equal(4, dynamicFields["Rotations"].GetProperty("defaultValue")[0][0].GetArrayLength());
        Assert.Equal(4, dynamicFields["Rotations"].GetProperty("defaultValue")[0][1].GetArrayLength());
        JsonElement signedZeroPair = Assert.Single(
            dynamicFields["SignedZeroIndexOverwrite"].GetProperty("defaultValue").EnumerateArray()
        );
        Assert.Equal(2, signedZeroPair[1].GetInt32());
        Assert.Single(dynamicFields["SignedZeroSet"].GetProperty("defaultValue").EnumerateArray());
        Assert.Equal(
            new[] { 1.0f, 2.0f, 3.0f },
            dynamicFields["OverloadPath"]
                .GetProperty("defaultValue")[0]
                .EnumerateArray()
                .Select(component => component.GetSingle())
        );
        Assert.Equal(
            new[] { 1.0f, 2.0f, 3.0f, 4.0f },
            dynamicFields["OverloadVectors"]
                .GetProperty("defaultValue")[0]
                .EnumerateArray()
                .Select(component => component.GetSingle())
        );
        Assert.Equal(
            new[] { 5.0f, 6.0f, 7.0f, 8.0f },
            dynamicFields["OverloadVectors"]
                .GetProperty("defaultValue")[1]
                .EnumerateArray()
                .Select(component => component.GetSingle())
        );
        Assert.Equal(
            new[] { 1.0f, 2.0f, 3.0f, 4.0f },
            dynamicFields["OverloadQuaternions"]
                .GetProperty("defaultValue")[0]
                .EnumerateArray()
                .Select(component => component.GetSingle())
        );

        string[] reloadKeys = ReloadTreeKeys(outputCompilation, "global::MyGame.NativeCollections");
        foreach (string fieldName in new[] { "_scores", "_modes", "Nodes", "Cameras", "Scripts" })
        {
            Assert.DoesNotContain(fieldName, reloadKeys);
        }

        string descriptorSource = Assert
            .Single(result.GeneratedSources, source => source.HintName == "GeneratedDescriptorManifest.g.cs")
            .SourceText.ToString();
        using var descriptorDocument = JsonDocument.Parse(
            ExtractGeneratedPropertyString(descriptorSource, "DescriptorManifestJson")
        );
        JsonElement descriptorComponent = Assert.Single(
            descriptorDocument.RootElement.GetProperty("components").EnumerateArray(),
            component => component.GetProperty("name").GetString() == "NativeCollections"
        );
        Dictionary<string, JsonElement> descriptorFields = descriptorComponent
            .GetProperty("fields")
            .EnumerateArray()
            .ToDictionary(field => field.GetProperty("name").GetString()!);

        JsonElement scoreType = descriptorFields["_scores"].GetProperty("ty");
        Assert.Equal("array", scoreType.GetProperty("kind").GetString());
        JsonElement pairType = scoreType.GetProperty("element");
        Assert.Equal("table", pairType.GetProperty("kind").GetString());
        Assert.Equal(
            new[] { "Key", "Value" },
            pairType.GetProperty("fields").EnumerateArray().Select(field => field.GetProperty("name").GetString())
        );
        Assert.Equal(
            new[] { "beta", "alpha" },
            descriptorFields["_scores"]
                .GetProperty("defaultValue")
                .EnumerateArray()
                .Select(pair => pair.GetProperty("Key").GetString())
        );
        JsonElement indexPair = Assert.Single(
            descriptorFields["IndexOverwrite"].GetProperty("defaultValue").EnumerateArray()
        );
        Assert.Equal(2, indexPair.GetProperty("Value").GetInt32());
        Assert.Equal(
            new[] { 3, 2 },
            descriptorFields["DeduplicatedSet"]
                .GetProperty("defaultValue")
                .EnumerateArray()
                .Select(value => value.GetInt32())
        );
        Assert.Equal(
            new[] { "First", "Second" },
            descriptorFields["_modes"]
                .GetProperty("ty")
                .GetProperty("element")
                .GetProperty("variants")
                .EnumerateArray()
                .Select(value => value.GetString())
        );
        Assert.Equal(
            new[] { 1, 2 },
            descriptorFields["_modes"]
                .GetProperty("ty")
                .GetProperty("element")
                .GetProperty("values")
                .EnumerateArray()
                .Select(value => value.GetInt32())
        );

        JsonElement cameraValueType = descriptorFields["Cameras"]
            .GetProperty("ty")
            .GetProperty("element")
            .GetProperty("fields")[1]
            .GetProperty("ty");
        Assert.Equal("componentRef", cameraValueType.GetProperty("kind").GetString());
        Assert.Equal(
            "acacia.render3d.Camera3D",
            cameraValueType.GetProperty("component_type").GetProperty("key").GetString()
        );

        JsonElement scriptElementType = descriptorFields["Scripts"].GetProperty("ty").GetProperty("element");
        Assert.Equal("componentRef", scriptElementType.GetProperty("kind").GetString());
        Assert.Equal(
            "script://GameAssembly/MyGame.OtherScript",
            scriptElementType.GetProperty("component_type").GetProperty("key").GetString()
        );
    }

    [Fact]
    public void BehaviourRegistrationGenerator_RejectsUnsupportedHashCollectionsAndComparers()
    {
        const string userCode = """
            using System;
            using System.Collections.Generic;
            using System.Numerics;
            using Acacia.Engine;
            using Acacia.Engine.Mathematics;

            namespace MyGame
            {
                public partial class InvalidCollections : AcaciaScript
                {
                    public Dictionary<Node, int> InvalidReferenceKeys = new();
                    public Dictionary<Color, int> InvalidColorKeys = new();
                    public Dictionary<int, Color> InvalidColorValues = new();
                    public HashSet<Color> InvalidColorElements = new();
                    public Dictionary<string, int> CustomDictionary = new(StringComparer.OrdinalIgnoreCase);
                    public HashSet<string> CustomSet = new(StringComparer.OrdinalIgnoreCase);
                    public Dictionary<string, int> NegativeDictionary = new(-1);
                    public HashSet<int> NegativeSet = new(-1);
                    public Dictionary<string, int> DuplicateAdd = new()
                    {
                        { "same", 1 },
                        { "same", 2 },
                    };
                    public Dictionary<Vector2, int> SignedZeroDuplicateAdd = new()
                    {
                        { new Vector2(-0.0f, 1.0f), 1 },
                        { new Vector2(+0.0f, 1.0f), 2 },
                    };
                }
            }
            """;

        SyntaxTree tree = CSharpSyntaxTree.ParseText(
            userCode,
            cancellationToken: TestContext.Current.CancellationToken
        );
        CSharpCompilation compilation = CSharpCompilation.Create(
            "BehaviourRegistrationGeneratorInvalidHashCollectionsTest",
            new[] { tree },
            PlatformReferences(),
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary).WithAllowUnsafe(true)
        );

        GeneratorDriver driver = CSharpGeneratorDriver.Create(
            new[] { new BehaviourRegistrationGenerator().AsSourceGenerator() }
        );
        driver = driver.RunGeneratorsAndUpdateCompilation(
            compilation,
            out _,
            out var diagnostics,
            TestContext.Current.CancellationToken
        );

        Diagnostic[] unsupportedTypes = diagnostics.Where(diagnostic => diagnostic.Id == "ACASER001").ToArray();
        Assert.Equal(4, unsupportedTypes.Length);
        Assert.Contains(unsupportedTypes, diagnostic => diagnostic.GetMessage().Contains("InvalidReferenceKeys"));
        Assert.Contains(unsupportedTypes, diagnostic => diagnostic.GetMessage().Contains("InvalidColorKeys"));
        Assert.Contains(unsupportedTypes, diagnostic => diagnostic.GetMessage().Contains("InvalidColorValues"));
        Assert.Contains(unsupportedTypes, diagnostic => diagnostic.GetMessage().Contains("InvalidColorElements"));

        Diagnostic[] unsupportedInitializers = diagnostics.Where(diagnostic => diagnostic.Id == "ACACIA008").ToArray();
        Assert.Equal(6, unsupportedInitializers.Length);
        Assert.Contains(unsupportedInitializers, diagnostic => diagnostic.GetMessage().Contains("CustomDictionary"));
        Assert.Contains(unsupportedInitializers, diagnostic => diagnostic.GetMessage().Contains("CustomSet"));
        Assert.Contains(unsupportedInitializers, diagnostic => diagnostic.GetMessage().Contains("NegativeDictionary"));
        Assert.Contains(unsupportedInitializers, diagnostic => diagnostic.GetMessage().Contains("NegativeSet"));
        Assert.Contains(unsupportedInitializers, diagnostic => diagnostic.GetMessage().Contains("DuplicateAdd"));
        Assert.Contains(unsupportedInitializers, diagnostic =>
            diagnostic.GetMessage().Contains("SignedZeroDuplicateAdd")
        );
        Assert.All(unsupportedTypes.Concat(unsupportedInitializers), diagnostic =>
            Assert.Equal(DiagnosticSeverity.Error, diagnostic.Severity)
        );
    }

    [Fact]
    public void BehaviourRegistrationGenerator_WovenRefElementArrays_KeepManifestTagsAndSkipSerializer()
    {
        // An array whose element is an AssetRef<T> (tag 17), a Node, or a Component
        // (tag 18) is a reference-element collection: each element is a 16-byte GUID
        // stored in DynamicScriptFields and resolved per access through the woven
        // accessors, exactly like a fixed reference field. The generator must (a) keep
        // each manifest entry as a dynamic array (kind 1) carrying the reference element
        // tag and does not serialize them -- native storage is authoritative.
        const string userCode = """
            using System.Collections.Generic;
            using Acacia.Engine;
            using Acacia.Engine.Rendering3D;

            namespace MyGame
            {
                public partial class RefWaypoints : AcaciaScript, IUpdate
                {
                    public AssetRef<NodeAsset>[] Assets;
                    public Node[] Nodes;
                    public Camera3D[] Cameras;
                    public Dictionary<string, int> Scores;
                    public void Update() {}
                }
            }
            """;

        SyntaxTree tree = CSharpSyntaxTree.ParseText(
            userCode,
            cancellationToken: TestContext.Current.CancellationToken
        );
        MetadataReference[] references = PlatformReferences();
        CSharpCompilation compilation = CSharpCompilation.Create(
            "BehaviourRegistrationGeneratorWovenRefArrayTest",
            new[] { tree },
            references,
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary).WithAllowUnsafe(true)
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
            s.HintName == "GeneratedEcsFieldManifest.g.cs"
        );
        string manifestJson = ExtractGeneratedConstString(manifest.SourceText.ToString(), "Json");
        Assert.Contains("\"name\":\"Assets\",\"kind\":1,\"elementTag\":17,\"keyTag\":0,\"valueTag\":0", manifestJson);
        Assert.Contains("\"name\":\"Nodes\",\"kind\":1,\"elementTag\":18,\"keyTag\":0,\"valueTag\":0", manifestJson);
        Assert.Contains("\"name\":\"Cameras\",\"kind\":1,\"elementTag\":18,\"keyTag\":0,\"valueTag\":0", manifestJson);
        Assert.Contains("\"name\":\"Scores\"", manifestJson);

        Assert.Empty(ReloadTreeKeys(outputCompilation, "global::MyGame.RefWaypoints"));
    }

    [Fact]
    public void BehaviourRegistrationGenerator_WovenRefElementLists_KeepManifestTagsAndSkipSerializer()
    {
        // The List<T> counterpart of the reference-element array case: a
        // List<AssetRef<T>> (tag 17), List<Node>, or List<Component> (tag 18) is a woven
        // reference-element collection. The generator keeps each manifest entry as a
        // dynamic list (kind 2) carrying the reference element tag, and skips
        // serialization.
        const string userCode = """
            using System.Collections.Generic;
            using Acacia.Engine;
            using Acacia.Engine.Rendering3D;

            namespace MyGame
            {
                public partial class RefWaypoints : AcaciaScript, IUpdate
                {
                    public List<AssetRef<NodeAsset>> Assets;
                    public List<Node> Nodes;
                    public List<Camera3D> Cameras;
                    public Dictionary<string, int> Scores;
                    public void Update() {}
                }
            }
            """;

        SyntaxTree tree = CSharpSyntaxTree.ParseText(
            userCode,
            cancellationToken: TestContext.Current.CancellationToken
        );
        MetadataReference[] references = PlatformReferences();
        CSharpCompilation compilation = CSharpCompilation.Create(
            "BehaviourRegistrationGeneratorWovenRefListTest",
            new[] { tree },
            references,
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary).WithAllowUnsafe(true)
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
            s.HintName == "GeneratedEcsFieldManifest.g.cs"
        );
        string manifestJson = ExtractGeneratedConstString(manifest.SourceText.ToString(), "Json");
        Assert.Contains("\"name\":\"Assets\",\"kind\":2,\"elementTag\":17,\"keyTag\":0,\"valueTag\":0", manifestJson);
        Assert.Contains("\"name\":\"Nodes\",\"kind\":2,\"elementTag\":18,\"keyTag\":0,\"valueTag\":0", manifestJson);
        Assert.Contains("\"name\":\"Cameras\",\"kind\":2,\"elementTag\":18,\"keyTag\":0,\"valueTag\":0", manifestJson);
        Assert.Contains("\"name\":\"Scores\"", manifestJson);

        Assert.Empty(ReloadTreeKeys(outputCompilation, "global::MyGame.RefWaypoints"));
    }
}
