using System.Collections.Immutable;
using System.Text.Json;
using Acacia.SourceGenerator;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;
using Xunit;

namespace Acacia.Engine.Tests;

public partial class SourceGeneratorTests
{
    [Fact]
    public void BehaviourRegistrationGenerator_EmitsCanonicalDeclarationDefaultsAcrossManifests()
    {
        AssertEngineTypeKeysResolveAgainstEngineMetadata();

        const string userCode = """
            #nullable enable
            using System;
            using System.Collections.Generic;
            using System.Numerics;
            using Acacia.Engine;

            namespace MyGame
            {
                public enum SpawnMode
                {
                    First = 1,
                    Second = 2,
                }

                public enum SignedMode : sbyte
                {
                    Negative = -3,
                }

                public enum WideMode : ushort
                {
                    High = 60000,
                }

                public partial class Defaults : AcaciaScript
                {
                    public float Speed = 3.5f;
                    public int Lives;
                    public bool Enabled = true;
                    public SpawnMode Mode = SpawnMode.Second;
                    public sbyte Bias = -7;
                    public ushort Capacity = 65000;
                    public char Marker = '\u03a9';
                    public SignedMode Signed = SignedMode.Negative;
                    public WideMode Wide = WideMode.High;
                    public Vector3 Position = new Vector3(1.0f, 2.0f, 3.0f);
                    public Vector2 ZeroPosition = new Vector2();
                    public Quaternion Rotation = Quaternion.Identity;
                    public Quaternion ZeroRotation = new Quaternion();
                    public Quaternion ImplicitZeroRotation;
                    public string Label = "player";
                    public string EmptyLabel = string.Empty;
                    public string? OptionalLabel;
                    public string? ExplicitNullLabel = null;
                    public int[]? NullArray;
                    public int[] ExplicitDefaultArray = default;
                    public int[] EmptyArray = Array.Empty<int>();
                    public int[] Checkpoints = new[] { 1, 0, 3 };
                    public int[] CollectionExpressionArray = [5, 8, 13];
                    public char[] Letters = new[] { 'A', 'z' };
                    public List<int>? NullList;
                    public List<int>? ExplicitNullList = null;
                    public List<int> EmptyList = new();
                    public List<int> Thresholds = new() { 2, 4, 8 };
                    public List<int> CollectionExpressionList = [3, 6, 9];
                    public HashSet<int> CollectionExpressionSet = [3, 2, 3];
                    public Dictionary<string, int> EmptyCollectionExpressionDictionary = [];
                    public AssetRef<NodeAsset> EmptyAsset = new();
                }
            }
            """;

        SyntaxTree tree = CSharpSyntaxTree.ParseText(
            userCode,
            cancellationToken: TestContext.Current.CancellationToken
        );
        CSharpCompilation compilation = CSharpCompilation.Create(
            "BehaviourRegistrationGeneratorDefaultsTest",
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
            "\"name\":\"Speed\",\"rustType\":\"f32\",\"size\":4,\"align\":4,\"typeTag\":0,\"replicated\":false,\""
                + "predict\":false,\"interpolate\":false,\"hasInitializer\":true,\"defaultValue\":3.5",
            ecsManifest
        );
        Assert.Contains(
            "\"name\":\"Lives\",\"rustType\":\"i32\",\"size\":4,\"align\":4,\"typeTag\":1,\"replicated\":false,\""
                + "predict\":false,\"interpolate\":false,\"hasInitializer\":false,\"defaultValue\":0",
            ecsManifest
        );
        Assert.Contains(
            "\"name\":\"Enabled\",\"rustType\":\"u8\",\"size\":1,\"align\":1,\"typeTag\":2,\"replicated\":false,\""
                + "predict\":false,\"interpolate\":false,\"hasInitializer\":true,\"defaultValue\":true",
            ecsManifest
        );
        Assert.Contains(
            "\"name\":\"Mode\",\"rustType\":\"i32\",\"size\":4,\"align\":4,\"typeTag\":1,\"replicated\":false,\""
                + "predict\":false,\"interpolate\":false,\"hasInitializer\":true,\"defaultValue\":2",
            ecsManifest
        );
        Assert.Contains(
            "\"name\":\"Bias\",\"rustType\":\"i8\",\"size\":1,\"align\":1,\"typeTag\":14,\"replicated\":false,\""
                + "predict\":false,\"interpolate\":false,\"hasInitializer\":true,\"defaultValue\":-7",
            ecsManifest
        );
        Assert.Contains(
            "\"name\":\"Capacity\",\"rustType\":\"u16\",\"size\":2,\"align\":2,\"typeTag\":15,\"replicated\":false,\""
                + "predict\":false,\"interpolate\":false,\"hasInitializer\":true,\"defaultValue\":65000",
            ecsManifest
        );
        Assert.Contains(
            "\"name\":\"Marker\",\"rustType\":\"u16\",\"size\":2,\"align\":2,\"typeTag\":16,\"replicated\":false,\""
                + "predict\":false,\"interpolate\":false,\"hasInitializer\":true,\"defaultValue\":937",
            ecsManifest
        );
        Assert.Contains(
            "\"name\":\"Signed\",\"rustType\":\"i8\",\"size\":1,\"align\":1,\"typeTag\":14,\"replicated\":false,\""
                + "predict\":false,\"interpolate\":false,\"hasInitializer\":true,\"defaultValue\":-3",
            ecsManifest
        );
        Assert.Contains(
            "\"name\":\"Wide\",\"rustType\":\"u16\",\"size\":2,\"align\":2,\"typeTag\":15,\"replicated\":false,\""
                + "predict\":false,\"interpolate\":false,\"hasInitializer\":true,\"defaultValue\":60000",
            ecsManifest
        );
        Assert.Contains(
            "\"name\":\"Position\",\"rustType\":\"[f32; 3]\",\"size\":12,\"align\":4,\"typeTag\":9,\"replicated\":"
                + "false,\"predict\":false,\"interpolate\":false,\"hasInitializer\":true,\"defaultValue\":[1.0,2.0,3."
                + "0]",
            ecsManifest
        );
        Assert.Contains(
            "\"name\":\"ZeroPosition\",\"rustType\":\"[f32; 2]\",\"size\":8,\"align\":4,\"typeTag\":8,\"replicated\":"
                + "false,\"predict\":false,\"interpolate\":false,\"hasInitializer\":true,\"defaultValue\":[0.0,0.0]",
            ecsManifest
        );
        Assert.Contains(
            "\"name\":\"Rotation\",\"rustType\":\"[f32; 4]\",\"size\":16,\"align\":4,\"typeTag\":11,\"replicated\":"
                + "false,\"predict\":false,\"interpolate\":false,\"hasInitializer\":true,\"defaultValue\":[0.0,0.0,0.0,"
                + "1.0]",
            ecsManifest
        );
        Assert.Contains(
            "\"name\":\"ZeroRotation\",\"rustType\":\"[f32; 4]\",\"size\":16,\"align\":4,\"typeTag\":11,\"replicated\":"
                + "false,\"predict\":false,\"interpolate\":false,\"hasInitializer\":true,\"defaultValue\":[0.0,0.0,0.0,"
                + "0.0]",
            ecsManifest
        );
        Assert.Contains(
            "\"name\":\"ImplicitZeroRotation\",\"rustType\":\"[f32; 4]\",\"size\":16,\"align\":4,\"typeTag\":11,\""
                + "replicated\":false,\"predict\":false,\"interpolate\":false,\"hasInitializer\":false,\"defaultValue\""
                + ":[0.0,0.0,0.0,0.0]",
            ecsManifest
        );
        Assert.Contains(
            "\"name\":\"EmptyAsset\",\"rustType\":\"[u8; 16]\",\"size\":16,\"align\":1,\"typeTag\":17,\"replicated\":"
                + "false,\"predict\":false,\"interpolate\":false,\"hasInitializer\":true,\"defaultValue\":null",
            ecsManifest
        );
        Assert.Contains(
            "\"name\":\"Label\",\"kind\":0,\"elementTag\":0,\"keyTag\":0,\"valueTag\":13,\"replicated\":false,\""
                + "predict\":false,\"interpolate\":false,\"hasInitializer\":true,\"defaultValue\":\"player\"",
            ecsManifest
        );
        Assert.Contains(
            "\"name\":\"EmptyLabel\",\"kind\":0,\"elementTag\":0,\"keyTag\":0,\"valueTag\":13,\"replicated\":false,\""
                + "predict\":false,\"interpolate\":false,\"hasInitializer\":true,\"defaultValue\":\"\"",
            ecsManifest
        );
        Assert.Contains(
            "\"name\":\"OptionalLabel\",\"kind\":0,\"elementTag\":0,\"keyTag\":0,\"valueTag\":13,\"replicated\":false,"
                + "\"predict\":false,\"interpolate\":false,\"hasInitializer\":false,\"defaultValue\":null",
            ecsManifest
        );
        Assert.Contains(
            "\"name\":\"ExplicitNullLabel\",\"kind\":0,\"elementTag\":0,\"keyTag\":0,\"valueTag\":13,\"replicated\":"
                + "false,\"predict\":false,\"interpolate\":false,\"hasInitializer\":true,\"defaultValue\":null",
            ecsManifest
        );
        Assert.Contains(
            "\"name\":\"NullArray\",\"kind\":1,\"elementTag\":1,\"keyTag\":0,\"valueTag\":0,\"replicated\":false,\""
                + "predict\":false,\"interpolate\":false,\"hasInitializer\":false,\"defaultValue\":null",
            ecsManifest
        );
        Assert.Contains(
            "\"name\":\"ExplicitDefaultArray\",\"kind\":1,\"elementTag\":1,\"keyTag\":0,\"valueTag\":0,\"replicated\":"
                + "false,\"predict\":false,\"interpolate\":false,\"hasInitializer\":true,\"defaultValue\":null",
            ecsManifest
        );
        Assert.Contains(
            "\"name\":\"EmptyArray\",\"kind\":1,\"elementTag\":1,\"keyTag\":0,\"valueTag\":0,\"replicated\":false,\""
                + "predict\":false,\"interpolate\":false,\"hasInitializer\":true,\"defaultValue\":[]",
            ecsManifest
        );
        Assert.Contains(
            "\"name\":\"Checkpoints\",\"kind\":1,\"elementTag\":1,\"keyTag\":0,\"valueTag\":0,\"replicated\":false,\""
                + "predict\":false,\"interpolate\":false,\"hasInitializer\":true,\"defaultValue\":[1,0,3]",
            ecsManifest
        );
        Assert.Contains(
            "\"name\":\"CollectionExpressionArray\",\"kind\":1,\"elementTag\":1,\"keyTag\":0,\"valueTag\":0,\""
                + "replicated\":false,\"predict\":false,\"interpolate\":false,\"hasInitializer\":true,\"defaultValue\":"
                + "[5,8,13]",
            ecsManifest
        );
        Assert.Contains(
            "\"name\":\"Letters\",\"kind\":1,\"elementTag\":16,\"keyTag\":0,\"valueTag\":0,\"replicated\":false,\""
                + "predict\":false,\"interpolate\":false,\"hasInitializer\":true,\"defaultValue\":[65,122]",
            ecsManifest
        );
        Assert.Contains(
            "\"name\":\"NullList\",\"kind\":2,\"elementTag\":1,\"keyTag\":0,\"valueTag\":0,\"replicated\":false,\""
                + "predict\":false,\"interpolate\":false,\"hasInitializer\":false,\"defaultValue\":null",
            ecsManifest
        );
        Assert.Contains(
            "\"name\":\"ExplicitNullList\",\"kind\":2,\"elementTag\":1,\"keyTag\":0,\"valueTag\":0,\"replicated\":"
                + "false,\"predict\":false,\"interpolate\":false,\"hasInitializer\":true,\"defaultValue\":null",
            ecsManifest
        );
        Assert.Contains(
            "\"name\":\"EmptyList\",\"kind\":2,\"elementTag\":1,\"keyTag\":0,\"valueTag\":0,\"replicated\":false,\""
                + "predict\":false,\"interpolate\":false,\"hasInitializer\":true,\"defaultValue\":[]",
            ecsManifest
        );
        Assert.Contains(
            "\"name\":\"Thresholds\",\"kind\":2,\"elementTag\":1,\"keyTag\":0,\"valueTag\":0,\"replicated\":false,\""
                + "predict\":false,\"interpolate\":false,\"hasInitializer\":true,\"defaultValue\":[2,4,8]",
            ecsManifest
        );
        Assert.Contains(
            "\"name\":\"CollectionExpressionList\",\"kind\":2,\"elementTag\":1,\"keyTag\":0,\"valueTag\":0,\""
                + "replicated\":false,\"predict\":false,\"interpolate\":false,\"hasInitializer\":true,\"defaultValue\":"
                + "[3,6,9]",
            ecsManifest
        );
        Assert.Contains(
            "\"name\":\"CollectionExpressionSet\",\"kind\":4,\"elementTag\":1,\"keyTag\":0,\"valueTag\":0,\""
                + "replicated\":false,\"predict\":false,\"interpolate\":false,\"hasInitializer\":true,\"defaultValue\":"
                + "[3,2]",
            ecsManifest
        );
        Assert.Contains(
            "\"name\":\"EmptyCollectionExpressionDictionary\",\"kind\":3,\"elementTag\":0,\"keyTag\":13,\"valueTag\":1,"
                + "\"replicated\":false,\"predict\":false,\"interpolate\":false,\"hasInitializer\":true,\""
                + "defaultValue\":[]",
            ecsManifest
        );

        string descriptorSource = Assert
            .Single(result.GeneratedSources, source => source.HintName == "GeneratedDescriptorManifest.g.cs")
            .SourceText.ToString();

        using var descriptorDocument = JsonDocument.Parse(
            ExtractGeneratedPropertyString(descriptorSource, "DescriptorManifestJson")
        );
        var descriptorFields = descriptorDocument
            .RootElement.GetProperty("components")[0]
            .GetProperty("fields")
            .EnumerateArray()
            .ToDictionary(field => field.GetProperty("name").GetString()!);
        Assert.Equal(3.5, descriptorFields["Speed"].GetProperty("defaultValue").GetDouble());
        Assert.Equal(2, descriptorFields["Mode"].GetProperty("defaultValue").GetInt32());
        Assert.Equal(
            new[] { "First", "Second" },
            descriptorFields["Mode"]
                .GetProperty("ty")
                .GetProperty("variants")
                .EnumerateArray()
                .Select(value => value.GetString())
        );
        Assert.Equal(
            new[] { 1, 2 },
            descriptorFields["Mode"]
                .GetProperty("ty")
                .GetProperty("values")
                .EnumerateArray()
                .Select(value => value.GetInt32())
        );
        Assert.Equal(-3, descriptorFields["Signed"].GetProperty("defaultValue").GetInt32());
        Assert.Equal(
            new[] { -3 },
            descriptorFields["Signed"]
                .GetProperty("ty")
                .GetProperty("values")
                .EnumerateArray()
                .Select(value => value.GetInt32())
        );
        Assert.Equal(
            new[] { 0.0, 0.0, 0.0, 0.0 },
            descriptorFields["ImplicitZeroRotation"]
                .GetProperty("defaultValue")
                .EnumerateArray()
                .Select(value => value.GetDouble())
        );
        Assert.False(descriptorFields["OptionalLabel"].TryGetProperty("defaultValue", out _));
        Assert.Empty(descriptorFields["EmptyArray"].GetProperty("defaultValue").EnumerateArray());
        Assert.Equal(
            new[] { 2, 4, 8 },
            descriptorFields["Thresholds"]
                .GetProperty("defaultValue")
                .EnumerateArray()
                .Select(value => value.GetInt32())
        );
        Assert.Equal(
            new[] { 5, 8, 13 },
            descriptorFields["CollectionExpressionArray"]
                .GetProperty("defaultValue")
                .EnumerateArray()
                .Select(value => value.GetInt32())
        );
        Assert.Equal(
            new[] { 3, 6, 9 },
            descriptorFields["CollectionExpressionList"]
                .GetProperty("defaultValue")
                .EnumerateArray()
                .Select(value => value.GetInt32())
        );
        Assert.Equal(
            new[] { 3, 2 },
            descriptorFields["CollectionExpressionSet"]
                .GetProperty("defaultValue")
                .EnumerateArray()
                .Select(value => value.GetInt32())
        );
        Assert.Equal(
            new[] { "A", "z" },
            descriptorFields["Letters"].GetProperty("defaultValue").EnumerateArray().Select(value => value.GetString())
        );
    }

    [Fact]
    public void BehaviourRegistrationGenerator_ReferenceDescriptorsMatchRustFixture()
    {
        const string userCode = """
            #nullable enable
            using System.Collections.Generic;
            using Acacia.Engine;
            using Acacia.Engine.Rendering3D;

            namespace MyGame
            {
                public abstract partial class OtherScript : AcaciaScript
                {
                }

                public partial class ReferenceHolder : AcaciaScript
                {
                    public Node? TargetNode;
                    public Camera3D? TargetCamera;
                    public OtherScript? TargetScript;
                    public Node?[]? TargetNodes;
                    public List<Camera3D?>? TargetCameras;
                    public OtherScript?[]? TargetScripts;
                }
            }
            """;

        SyntaxTree tree = CSharpSyntaxTree.ParseText(
            userCode,
            cancellationToken: TestContext.Current.CancellationToken
        );
        CSharpCompilation compilation = CSharpCompilation.Create(
            "BehaviourRegistrationGeneratorReferenceDescriptorTest",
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
        string descriptorSource = Assert
            .Single(result.GeneratedSources, source => source.HintName == "GeneratedDescriptorManifest.g.cs")
            .SourceText.ToString();

        using var descriptorDocument = JsonDocument.Parse(
            ExtractGeneratedPropertyString(descriptorSource, "DescriptorManifestJson")
        );
        JsonElement descriptorComponent = Assert.Single(
            descriptorDocument.RootElement.GetProperty("components").EnumerateArray(),
            component => component.GetProperty("name").GetString() == "ReferenceHolder"
        );
        Dictionary<string, JsonElement> descriptorTypes = descriptorComponent
            .GetProperty("fields")
            .EnumerateArray()
            .ToDictionary(field => field.GetProperty("name").GetString()!, field => field.GetProperty("ty"));

        string fixturePath = Path.Combine(AppContext.BaseDirectory, "Fixtures", "reference_field_types.json");
        using var fixtureDocument = JsonDocument.Parse(File.ReadAllText(fixturePath));
        AssertGeneratedTypesMatchFixture(fixtureDocument.RootElement.GetProperty("descriptorTypes"), descriptorTypes);

        static void AssertGeneratedTypesMatchFixture(
            JsonElement expectedTypes,
            IReadOnlyDictionary<string, JsonElement> generatedTypes
        )
        {
            foreach (JsonProperty expected in expectedTypes.EnumerateObject())
            {
                Assert.True(
                    generatedTypes.TryGetValue(expected.Name, out JsonElement actual),
                    $"Generated manifest is missing field '{expected.Name}'."
                );
                Assert.True(
                    JsonElement.DeepEquals(expected.Value, actual),
                    $"Generated field type for '{expected.Name}' did not match the Rust fixture. "
                        + $"Expected {expected.Value.GetRawText()}, got {actual.GetRawText()}."
                );
            }
        }
    }

    [Fact]
    public void BehaviourRegistrationGenerator_ReportsConstructorWritesToSerializedFields()
    {
        const string userCode = """
            using Acacia.Engine;

            namespace MyGame
            {
                public partial class BadDefaults : AcaciaScript
                {
                    public float Speed;
                    [SerializeField] private int _count;
                    public Dictionary<string, int> Lookup = new();

                    public BadDefaults(BadDefaults other)
                    {
                        Speed = 4.0f;
                        _count += 2;
                        _count++;
                        Lookup = new Dictionary<string, int>();
                        other.Speed = 9.0f;
                    }
                }
            }
            """;

        SyntaxTree tree = CSharpSyntaxTree.ParseText(
            userCode,
            cancellationToken: TestContext.Current.CancellationToken
        );
        CSharpCompilation compilation = CSharpCompilation.Create(
            "BehaviourRegistrationGeneratorConstructorWriteTest",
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

        Diagnostic[] writes = diagnostics
            .Where(diagnostic => diagnostic.Id == "ACACIA007")
            .OrderBy(diagnostic => diagnostic.Location.SourceSpan.Start)
            .ToArray();
        Assert.Equal(3, writes.Length);
        Assert.Contains("Speed", writes[0].GetMessage());
        Assert.Contains("_count", writes[1].GetMessage());
        Assert.Contains("_count", writes[2].GetMessage());
        Assert.All(writes, diagnostic => Assert.Equal(DiagnosticSeverity.Error, diagnostic.Severity));
    }

    [Fact]
    public void BehaviourRegistrationGenerator_WovenString_SkipsSerializerButKeepsManifest()
    {
        // A serialized string is woven into a native-storage-backed property (its
        // value lives in DynamicScriptFields and survives an ALC hot-reload there),
        // so the generator must (a) keep its manifest entry as a dynamic scalar with
        // valueTag 13, (b) NOT emit the retired generated source, and (c) NOT persist
        // it through the managed serializer, which would fight the authoritative
        // native value on restore. The sibling Dictionary is also native-backed.
        const string userCode = """
            using System.Collections.Generic;
            using Acacia.Engine;

            namespace MyGame
            {
                public partial class Greeter : AcaciaScript, IUpdate
                {
                    public string Message;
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
            "BehaviourRegistrationGeneratorWovenStringTest",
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

        // (a) The ECS field manifest keeps the string as a dynamic scalar (kind 0)
        // with the dynamic-string value tag 13, so the weaver and native side learn
        // to weave and store it.
        GeneratedSourceResult manifest = Assert.Single(result.GeneratedSources, s =>
            s.HintName == "GeneratedEcsFieldManifest.g.cs"
        );
        string manifestJson = ExtractGeneratedConstString(manifest.SourceText.ToString(), "Json");
        Assert.Contains("\"name\":\"Message\",\"kind\":0,\"elementTag\":0,\"keyTag\":0,\"valueTag\":13", manifestJson);
        Assert.Contains("\"name\":\"Scores\",\"kind\":3,\"elementTag\":0,\"keyTag\":13,\"valueTag\":1", manifestJson);

        // (b) The retired source is gone entirely.
        Assert.DoesNotContain(result.GeneratedSources, s => s.HintName == "Script" + "Sync.g.cs");

        // (c) Neither native-backed field is persisted by the managed serializer.
        GeneratedSourceResult serializer = Assert.Single(result.GeneratedSources, s =>
            s.HintName == "ScriptSerializer.g.cs"
        );
        string serializerSource = serializer.SourceText.ToString();
        Assert.DoesNotContain("Message", serializerSource);
        Assert.DoesNotContain("Scores", serializerSource);
    }

    [Fact]
    public void BehaviourRegistrationGenerator_WovenArray_SkipsSerializerButKeepsManifest()
    {
        // A single-dimension array of a supported scalar element is woven into native
        // storage exactly like a string: its elements live in DynamicScriptFields and
        // are read/written element-wise through native accessors. The generator must
        // therefore (a) keep its manifest entry as a dynamic array (kind 1) carrying
        // its element tag and (b) NOT persist it through the
        // managed serializer, which would fight the authoritative native value on
        // restore. The sibling Dictionary is native-backed as well.
        const string userCode = """
            using System.Collections.Generic;
            using Acacia.Engine;

            namespace MyGame
            {
                public partial class Waypoints : AcaciaScript, IUpdate
                {
                    public int[] Numbers;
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
            "BehaviourRegistrationGeneratorWovenArrayTest",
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

        // (a) The ECS field manifest keeps the array as a dynamic array (kind 1) with
        // the int element tag (1), so the weaver and native side learn to weave and
        // store it.
        GeneratedSourceResult manifest = Assert.Single(result.GeneratedSources, s =>
            s.HintName == "GeneratedEcsFieldManifest.g.cs"
        );
        string manifestJson = ExtractGeneratedConstString(manifest.SourceText.ToString(), "Json");
        Assert.Contains("\"name\":\"Numbers\",\"kind\":1,\"elementTag\":1,\"keyTag\":0,\"valueTag\":0", manifestJson);
        Assert.Contains("\"name\":\"Scores\"", manifestJson);

        // (b) Neither native-backed collection is managed-serialized.
        GeneratedSourceResult serializer = Assert.Single(result.GeneratedSources, s =>
            s.HintName == "ScriptSerializer.g.cs"
        );
        string serializerSource = serializer.SourceText.ToString();
        Assert.DoesNotContain("Numbers", serializerSource);
        Assert.DoesNotContain("Scores", serializerSource);
    }

    [Fact]
    public void BehaviourRegistrationGenerator_WovenList_SkipsSerializerButKeepsManifest()
    {
        // A List<T> of a supported scalar element is woven into native storage exactly
        // like a single-dimension array: its elements live in DynamicScriptFields and
        // are read/written element-wise through the live AcaciaScriptList<T> view. The
        // generator must therefore (a) keep its manifest entry as a dynamic list
        // (kind 2) carrying its element tag and (b) NOT persist it
        // through the managed serializer, which would fight the authoritative native
        // value on restore. The sibling Dictionary is native-backed as well.
        const string userCode = """
            using System.Collections.Generic;
            using Acacia.Engine;

            namespace MyGame
            {
                public partial class Waypoints : AcaciaScript, IUpdate
                {
                    public List<int> Numbers;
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
            "BehaviourRegistrationGeneratorWovenListTest",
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

        // (a) The ECS field manifest keeps the list as a dynamic list (kind 2) with the
        // int element tag (1), so the weaver and native side learn to weave and store it.
        GeneratedSourceResult manifest = Assert.Single(result.GeneratedSources, s =>
            s.HintName == "GeneratedEcsFieldManifest.g.cs"
        );
        string manifestJson = ExtractGeneratedConstString(manifest.SourceText.ToString(), "Json");
        Assert.Contains("\"name\":\"Numbers\",\"kind\":2,\"elementTag\":1,\"keyTag\":0,\"valueTag\":0", manifestJson);
        Assert.Contains("\"name\":\"Scores\"", manifestJson);

        // (b) Neither native-backed collection is managed-serialized.
        GeneratedSourceResult serializer = Assert.Single(result.GeneratedSources, s =>
            s.HintName == "ScriptSerializer.g.cs"
        );
        string serializerSource = serializer.SourceText.ToString();
        Assert.DoesNotContain("Numbers", serializerSource);
        Assert.DoesNotContain("Scores", serializerSource);
    }

    /// <summary>
    /// Every inspector field attribute reaches the script's descriptor with its
    /// arguments, as the shared fixture spells it. The Rust twin of this script
    /// in acacia-editor-manifest's native manifest tests must give the same
    /// descriptor fields.
    /// </summary>
    [Fact]
    public void GroupAndFilePath_ReachTheDescriptor()
    {
        const string userCode = """
            using Acacia.Engine;

            namespace MyGame
            {
                public partial class Fighter : AcaciaScript
                {
                    [InspectorName("Health")]
                    [InspectorOrder(-2)]
                    [Tooltip("Hit points at spawn.")]
                    [Range(0.1f, 12f)]
                    [Group("Stats")]
                    public float max_health;
                    [FilePath("*.png")]
                    [EndGroup]
                    public string portrait = "";
                    [DirPath]
                    public string save_folder = "";
                    [Bitmask("Ground", "Water")]
                    public uint layers;
                    [HideInInspector]
                    public int secret;
                }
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
        string descriptorSource = Assert
            .Single(result.GeneratedSources, source => source.HintName == "GeneratedDescriptorManifest.g.cs")
            .SourceText.ToString();
        using JsonDocument descriptor = JsonDocument.Parse(
            ExtractGeneratedConstString(descriptorSource, "DescriptorManifestJsonLiteral")
        );
        JsonElement fighter = Assert.Single(
            descriptor.RootElement.GetProperty("components").EnumerateArray(),
            component => component.GetProperty("name").GetString() == "Fighter"
        );
        string[] actual = fighter.GetProperty("fields").EnumerateArray().Select(PresentedField).ToArray();

        using JsonDocument fixture = JsonDocument.Parse(
            File.ReadAllText(Path.Combine(AppContext.BaseDirectory, "Fixtures", "field_attribute_parity.json"))
        );
        string[] expected = fixture
            .RootElement.GetProperty("fields")
            .EnumerateArray()
            .Select(field => JsonSerializer.Serialize(field))
            .ToArray();

        // Compared as text, so an integer where the fixture has a float, or a
        // reordered argument, is a mismatch too.
        Assert.Equal(expected, actual);

        static string PresentedField(JsonElement field) =>
            "{\"name\":"
            + JsonSerializer.Serialize(field.GetProperty("name"))
            + ",\"displayName\":"
            + JsonSerializer.Serialize(field.GetProperty("displayName"))
            + ",\"attributes\":"
            + JsonSerializer.Serialize(field.GetProperty("attributes"))
            + ",\"visibility\":"
            + JsonSerializer.Serialize(field.GetProperty("visibility"))
            + "}";
    }
}
