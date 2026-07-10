using System.Collections.Immutable;
using System.Text;
using Acacia.SourceGenerator;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;
using Microsoft.CodeAnalysis.Diagnostics;
using Microsoft.CodeAnalysis.Text;
using Xunit;

namespace Acacia.Engine.Tests;

public class SourceGeneratorTests
{
    [Fact]
    public void XxHash64_EmptyInput_MatchesReferenceVector()
    {
        ulong hash = XxHash64.Hash(Array.Empty<byte>());
        Assert.Equal(0xEF46DB3751D8E999UL, hash);
    }

    [Fact]
    public void XxHash64_SingleByte_MatchesReferenceVector()
    {
        ulong hash = XxHash64.Hash(new byte[] { (byte)'a' });
        Assert.Equal(0xD24EC4F1A98C6E5BUL, hash);
    }

    [Fact]
    public void XxHash64_IsDeterministic()
    {
        byte[] input = Encoding.UTF8.GetBytes("TestScript");
        ulong hash1 = XxHash64.Hash(input);
        ulong hash2 = XxHash64.Hash(input);
        Assert.Equal(hash1, hash2);
    }

    [Fact]
    public void XxHash64_DifferentInputs_ProduceDifferentHashes()
    {
        byte[] a = Encoding.UTF8.GetBytes("TestScript");
        byte[] b = Encoding.UTF8.GetBytes("OtherScript");
        Assert.NotEqual(XxHash64.Hash(a), XxHash64.Hash(b));
    }

    [Fact]
    public void XxHash64_TestScript_IsNonZero()
    {
        byte[] input = Encoding.UTF8.GetBytes("TestScript");
        ulong hash = XxHash64.Hash(input);
        Assert.NotEqual(0UL, hash);
    }

    [Fact]
    public void XxHash64_FullyQualifiedName_IsNonZero()
    {
        byte[] input = Encoding.UTF8.GetBytes("MyGame.Scripts.PlayerController");
        ulong hash = XxHash64.Hash(input);
        Assert.NotEqual(0UL, hash);
    }

    [Fact]
    public void XxHash64_LargeInput_Works()
    {
        byte[] input = new byte[64];
        for (int i = 0; i < input.Length; i++)
        {
            input[i] = (byte)(i & 0xFF);
        }
        ulong hash = XxHash64.Hash(input);
        Assert.NotEqual(0UL, hash);
    }

    [Fact]
    public void InputActionsGenerator_EmitsCachedTypedActionHandles()
    {
        const string asset = """
type = "InputActionMapAsset"

[maps.Gameplay.actions.Jump]
type = "Button"

[maps.Gameplay.actions.Move]
type = "Vector2"

[maps.Gameplay.actions.Any]
type = "PassThrough"
""";

        SyntaxTree tree = CSharpSyntaxTree.ParseText("namespace Test { }");
        MetadataReference[] references = PlatformReferences();
        CSharpCompilation compilation = CSharpCompilation.Create(
            "InputGeneratorTest",
            new[] { tree },
            references,
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary));

        var additionalText = new InMemoryAdditionalText("/tmp/input.acaciadata", asset);
        GeneratorDriver driver = CSharpGeneratorDriver.Create(
            new[] { new InputActionsGenerator().AsSourceGenerator() },
            additionalTexts: new[] { additionalText });
        driver = driver.RunGeneratorsAndUpdateCompilation(compilation, out Compilation outputCompilation, out var diagnostics);

        Assert.DoesNotContain(diagnostics, d => d.Severity == DiagnosticSeverity.Error);
        Assert.DoesNotContain(outputCompilation.GetDiagnostics(), d => d.Severity == DiagnosticSeverity.Error);

        GeneratorRunResult result = Assert.Single(driver.GetRunResult().Results);
        GeneratedSourceResult generated = Assert.Single(result.GeneratedSources);
        string source = generated.SourceText.ToString();

        Assert.Contains("private static readonly InputAction<bool> s_Jump = Input.ResolveAction(\"Gameplay/Jump\", InputTypes.Button);", source);
        Assert.Contains("public static InputAction<bool> Jump => s_Jump;", source);
        Assert.Contains("private static readonly InputAction<Vector2> s_Move = Input.ResolveAction(\"Gameplay/Move\", InputTypes.Vector2);", source);
        Assert.Contains("private static readonly InputAction<InputValue> s_Any = Input.ResolveAction(\"Gameplay/Any\", InputTypes.Value);", source);
        Assert.DoesNotContain("InputButtonAction", source);
        Assert.DoesNotContain("InputVector2Action", source);
    }

    [Fact]
    public void InputActionsGenerator_EmitsEditorDeclaredValueTypes()
    {
        const string asset = """
type = "InputActionMapAsset"

[valueTypes.HandJoint]
actuation = { field = "Tracked", equals = true }
fields = [
  { name = "Position", type = "Vector3" },
  { name = "Rotation", type = "Quaternion" },
  { name = "Tracked", type = "Button" },
]

[maps.XR.actions.LeftIndexTip]
type = "PassThrough"
value = "HandJoint"
""";

        SyntaxTree tree = CSharpSyntaxTree.ParseText("namespace Test { }");
        MetadataReference[] references = PlatformReferences();
        CSharpCompilation compilation = CSharpCompilation.Create(
            "InputGeneratorTest",
            new[] { tree },
            references,
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary));

        var additionalText = new InMemoryAdditionalText("/tmp/input.acaciadata", asset);
        GeneratorDriver driver = CSharpGeneratorDriver.Create(
            new[] { new InputActionsGenerator().AsSourceGenerator() },
            additionalTexts: new[] { additionalText });
        driver = driver.RunGeneratorsAndUpdateCompilation(compilation, out Compilation outputCompilation, out var diagnostics);

        Assert.DoesNotContain(diagnostics, d => d.Severity == DiagnosticSeverity.Error);
        Assert.DoesNotContain(outputCompilation.GetDiagnostics(), d => d.Severity == DiagnosticSeverity.Error);

        GeneratorRunResult result = Assert.Single(driver.GetRunResult().Results);
        GeneratedSourceResult generated = Assert.Single(result.GeneratedSources);
        string source = generated.SourceText.ToString();
        ulong typeId = XxHash64.Hash(Encoding.UTF8.GetBytes("Acacia.InputValueType:HandJoint"));
        ulong schemaHash = XxHash64.Hash(Encoding.UTF8.GetBytes(
            "Acacia.InputValueSchema:HandJoint\0Position:Vector3\0Rotation:Quaternion\0Tracked:bool"));

        Assert.Contains("public readonly struct HandJoint", source);
        Assert.Contains("public Vector3 Position { get; }", source);
        Assert.Contains("public Quaternion Rotation { get; }", source);
        Assert.Contains("public bool Tracked { get; }", source);
        Assert.Contains("public static class ValueTypes", source);
        Assert.Contains("public static InputValueType<HandJoint> HandJoint { get; }", source);
        Assert.Contains(
            $"InputValueType<HandJoint>.Custom(\"HandJoint\", {typeId}UL, {schemaHash}UL, 29, TryReadHandJoint);",
            source);
        Assert.Contains($"value.TryGetCustom({typeId}UL, {schemaHash}UL", source);
        Assert.Contains(", 29, TryReadHandJoint);", source);
        Assert.Contains("memory.Length != 29", source);
        Assert.Contains("private static readonly InputAction<HandJoint> s_LeftIndexTip = Input.ResolveAction(\"XR/LeftIndexTip\", Actions.ValueTypes.HandJoint);", source);
    }

    [Fact]
    public void XxHash3_MatchesRustReferenceVectors()
    {
        // Reference vectors taken from xxhash-rust's xxh3::xxh3_64.
        // Locked here to detect drift between the C# generator and the Rust
        // derive used by acacia-net.
        Assert.Equal(0x2D06800538D394C2UL, XxHash3.Hash(Array.Empty<byte>()));
        Assert.Equal(0xE6C632B61E964E1FUL, XxHash3.Hash(Encoding.UTF8.GetBytes("a")));
        Assert.Equal(0x9555E8555C62DCFDUL, XxHash3.Hash(Encoding.UTF8.GetBytes("hello")));
        // Locks to the same snapshot that core/message.rs:message_type_id_snapshot_locked_value asserts.
        Assert.Equal(0x7B449B1AB6E5C385UL, XxHash3.Hash(Encoding.UTF8.GetBytes("acacia_net::core::message::SnapshotProbe")));
    }

    [Fact]
    public void NetworkingGenerator_EmitsMessageTypeIdAndCodecs()
    {
        const string userCode = """
            using System.Collections.Generic;
            using Acacia.Engine;

            namespace MyGame.Combat
            {
                [NetMessage(Channel = ChannelKind.Unreliable)]
                public struct RequestFire : INetMessage
                {
                    public uint Sequence;
                    public float Damage;
                }

                [NetMessage]
                public struct ChatMessage : INetMessage
                {
                    public string Text;
                    public List<int> Mentions;
                }
            }

            namespace MyGame.Player
            {
                public class PlayerState : AcaciaScript
                {
                    [Replicated] public float Health;
                }

                [ServerOnly]
                public class EnemyAI : AcaciaScript { }
            }
            """;

        SyntaxTree tree = CSharpSyntaxTree.ParseText(userCode);
        MetadataReference[] references = PlatformReferences();
        CSharpCompilation compilation = CSharpCompilation.Create(
            "NetworkingGeneratorTest",
            new[] { tree },
            references,
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary, allowUnsafe: true));

        GeneratorDriver driver = CSharpGeneratorDriver.Create(new NetworkingGenerator());
        driver = driver.RunGeneratorsAndUpdateCompilation(compilation, out Compilation outputCompilation, out var diagnostics);

        Assert.DoesNotContain(diagnostics, d => d.Severity == DiagnosticSeverity.Error);
        Assert.DoesNotContain(outputCompilation.GetDiagnostics(), d => d.Severity == DiagnosticSeverity.Error);

        GeneratorRunResult result = Assert.Single(driver.GetRunResult().Results);
        GeneratedSourceResult generated = Assert.Single(result.GeneratedSources);
        string source = generated.SourceText.ToString();

        // MessageTypeId hashes match xxh3-64 of the namespace-qualified path
        // (validated against the Rust derive's input convention).
        ulong requestFireHash = XxHash3.HashUtf8("MyGame.Combat::RequestFire");
        ulong chatMessageHash = XxHash3.HashUtf8("MyGame.Combat::ChatMessage");

        Assert.Contains($"public const ulong MessageTypeId = 0x{requestFireHash:X16}UL;", source);
        Assert.Contains($"public const ulong MessageTypeId = 0x{chatMessageHash:X16}UL;", source);
        Assert.Contains($"new MessageEntry(0x{requestFireHash:X16}UL, \"MyGame.Combat::RequestFire\", \"MyGame.Combat.RequestFire\", 2, 0),", source);
        Assert.Contains("(global::Acacia.Engine.ChannelKind)2,", source);
        Assert.Contains("internal static class RequestFire_Net", source);
        Assert.Contains("internal static class ChatMessage_Net", source);
        Assert.Contains("public static byte[] Encode(in global::MyGame.Combat.RequestFire message)", source);
        Assert.Contains("public static global::MyGame.Combat.RequestFire Decode(ReadOnlySpan<byte> bytes)", source);
        Assert.Contains("if (!r.IsExhausted)", source);
        // String encoding uses bincode-compatible WriteString (u64-LE length + UTF-8 bytes).
        Assert.Contains("w.WriteString(message.Text);", source);
        // List<int> encoding uses bincode-compatible u64-LE length prefix.
        Assert.Contains("w.WriteSeqLen(__c);", source);
        // Replicated-field-bearing script is registered for NetworkIdentity injection.
        Assert.Contains("NetworkIdentityRequiredScriptIds", source);
        Assert.Contains("MyGame.Player.PlayerState", source);
        // [ServerOnly] class is recorded so the runtime can mask callbacks on the wrong side.
        Assert.Contains("MyGame.Player.EnemyAI", source);
        Assert.Contains("public static byte ScriptSide(ulong scriptTypeId)", source);
        // The module initializer wires registration at assembly load.
        Assert.Contains("[ModuleInitializer]", source);
        Assert.Contains("NetworkRegistration.RegisterAll()", source);
    }

    [Fact]
    public void NetworkingGenerator_RejectsClassNetMessages()
    {
        const string userCode = """
            using Acacia.Engine;

            namespace MyGame.Combat
            {
                [NetMessage]
                public class BadMessage : INetMessage
                {
                    public uint Sequence;
                }
            }
            """;

        GeneratorRunResult result = RunNetworkingGenerator(
            userCode,
            out Compilation outputCompilation,
            out var diagnostics);

        Assert.Contains(diagnostics.Concat(outputCompilation.GetDiagnostics()), d => d.Id == "ACACIA105");
        Assert.Empty(result.GeneratedSources);
    }

    [Fact]
    public void NetworkingGenerator_RejectsNetMessagesWithoutMarkerInterface()
    {
        const string userCode = """
            using Acacia.Engine;

            namespace MyGame.Combat
            {
                [NetMessage]
                public struct MissingMarker
                {
                    public uint Sequence;
                }
            }
            """;

        GeneratorRunResult result = RunNetworkingGenerator(
            userCode,
            out Compilation outputCompilation,
            out var diagnostics);

        Assert.Contains(diagnostics.Concat(outputCompilation.GetDiagnostics()), d => d.Id == "ACACIA106");
        Assert.Empty(result.GeneratedSources);
    }

    [Fact]
    public void BehaviourRegistrationGenerator_EntryAssemblyBootstrap_InstallsPluginResolver()
    {
        const string userCode = """
            namespace Acacia.Engine
            {
                public abstract class AcaciaScript { }
            }

            namespace MyGame
            {
                public class Player : Acacia.Engine.AcaciaScript { }
            }
            """;

        SyntaxTree tree = CSharpSyntaxTree.ParseText(userCode);
        MetadataReference[] references = PlatformReferences();
        CSharpCompilation compilation = CSharpCompilation.Create(
            "BehaviourRegistrationGeneratorBootstrapTest",
            new[] { tree },
            references,
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary));

        // The acacia CLI marks the leaf game csproj with
        // <AcaciaEntryAssembly>true</AcaciaEntryAssembly>, which surfaces to the
        // generator as build_property.AcaciaEntryAssembly. Only the entry assembly
        // emits GeneratedRuntimeBootstrap (the FFI surface); library assemblies get
        // a public registration facade instead.
        var optionsProvider = new TestAnalyzerConfigOptionsProvider(
            new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase)
            {
                ["build_property.AcaciaGameAssembly"] = "true",
                ["build_property.AcaciaEntryAssembly"] = "true",
            });

        GeneratorDriver driver = CSharpGeneratorDriver.Create(
            new[] { new BehaviourRegistrationGenerator().AsSourceGenerator() },
            optionsProvider: optionsProvider);
        driver = driver.RunGeneratorsAndUpdateCompilation(compilation, out _, out var diagnostics);

        Assert.DoesNotContain(diagnostics, d => d.Severity == DiagnosticSeverity.Error);

        GeneratorRunResult result = Assert.Single(driver.GetRunResult().Results);
        GeneratedSourceResult bootstrap = Assert.Single(
            result.GeneratedSources,
            s => s.HintName == "GeneratedRuntimeBootstrap.g.cs");
        string source = bootstrap.SourceText.ToString();

        // The module initializer installs the per-assembly plugin import
        // resolver on the user game assembly.
        Assert.Contains("[System.Runtime.CompilerServices.ModuleInitializer]", source);
        Assert.Contains(
            "ScriptBridge.InstallPluginResolver(typeof(GeneratedRuntimeBootstrap).Assembly);",
            source);
    }

    [Fact]
    public void BehaviourRegistrationGenerator_LibraryAssembly_EmitsFacadeNotBootstrap()
    {
        const string userCode = """
            namespace Acacia.Engine
            {
                public abstract class AcaciaScript { }
            }

            namespace MyLib
            {
                public class Enemy : Acacia.Engine.AcaciaScript { }
            }
            """;

        SyntaxTree tree = CSharpSyntaxTree.ParseText(userCode);
        MetadataReference[] references = PlatformReferences();
        CSharpCompilation compilation = CSharpCompilation.Create(
            "MyLib",
            new[] { tree },
            references,
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary));

        // A referenced library game csproj sets AcaciaGameAssembly but NOT
        // AcaciaEntryAssembly: it must NOT emit the FFI bootstrap (that would be a
        // duplicate native export in the final link), only the public facade the
        // entry drives.
        var optionsProvider = new TestAnalyzerConfigOptionsProvider(
            new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase)
            {
                ["build_property.AcaciaGameAssembly"] = "true",
            });

        GeneratorDriver driver = CSharpGeneratorDriver.Create(
            new[] { new BehaviourRegistrationGenerator().AsSourceGenerator() },
            optionsProvider: optionsProvider);
        driver = driver.RunGeneratorsAndUpdateCompilation(compilation, out _, out var diagnostics);

        Assert.DoesNotContain(diagnostics, d => d.Severity == DiagnosticSeverity.Error);

        GeneratorRunResult result = Assert.Single(driver.GetRunResult().Results);
        Assert.DoesNotContain(
            result.GeneratedSources,
            s => s.HintName == "GeneratedRuntimeBootstrap.g.cs");

        GeneratedSourceResult facade = Assert.Single(
            result.GeneratedSources,
            s => s.HintName == "AcaciaGeneratedModule.g.cs");
        string source = facade.SourceText.ToString();
        Assert.Contains("namespace Acacia.Generated.Modules.", source);
        Assert.Contains("public static class AcaciaGeneratedModule", source);
        Assert.Contains("public static void RegisterScriptsForNativeHost()", source);
        Assert.Contains("global::Acacia.Engine.ScriptRegistration.RegisterAll();", source);
    }

    [Fact]
    public void BehaviourRegistrationGenerator_EntryBootstrap_DrivesReferencedModuleFacade()
    {
        MetadataReference engine = FakeEngineReference();
        MetadataReference library = CompileReference(
            "MyLib",
            """
            namespace MyLib
            {
                public class Enemy : Acacia.Engine.AcaciaScript { }
            }

            namespace Acacia.Generated.Modules.MyLib_abcdef01
            {
                public static class AcaciaGeneratedModule
                {
                    public static void RegisterScriptsForNativeHost() { }
                    public static void RegisterScriptFactoriesManagedOnly() { }
                    public static void RegisterData() { }
                    public static void RegisterSyncAndSerializers() { }
                }
            }
            """,
            engine);

        SyntaxTree tree = CSharpSyntaxTree.ParseText("""
            namespace MyGame
            {
                public class Player : Acacia.Engine.AcaciaScript { }
            }
            """);
        List<MetadataReference> references = CoreReferencesWithoutEngine();
        references.Add(engine);
        references.Add(library);
        CSharpCompilation compilation = CSharpCompilation.Create(
            "MyGame",
            new[] { tree },
            references,
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary));

        var optionsProvider = new TestAnalyzerConfigOptionsProvider(
            new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase)
            {
                ["build_property.AcaciaGameAssembly"] = "true",
                ["build_property.AcaciaEntryAssembly"] = "true",
            });

        GeneratorDriver driver = CSharpGeneratorDriver.Create(
            new[] { new BehaviourRegistrationGenerator().AsSourceGenerator() },
            optionsProvider: optionsProvider);
        driver = driver.RunGeneratorsAndUpdateCompilation(compilation, out _, out var diagnostics);

        Assert.DoesNotContain(diagnostics, d => d.Id == "ACACIA006");

        GeneratorRunResult result = Assert.Single(driver.GetRunResult().Results);
        GeneratedSourceResult bootstrap = Assert.Single(
            result.GeneratedSources,
            s => s.HintName == "GeneratedRuntimeBootstrap.g.cs");
        string source = bootstrap.SourceText.ToString();

        Assert.Contains(
            "global::Acacia.Generated.Modules.MyLib_abcdef01.AcaciaGeneratedModule.RegisterScriptsForNativeHost();",
            source);
        Assert.Contains(
            "global::Acacia.Generated.Modules.MyLib_abcdef01.AcaciaGeneratedModule.RegisterData();",
            source);
        Assert.Contains(
            "global::Acacia.Generated.Modules.MyLib_abcdef01.AcaciaGeneratedModule.RegisterSyncAndSerializers();",
            source);
        Assert.Contains(
            "global::Acacia.Generated.Modules.MyLib_abcdef01.AcaciaGeneratedModule.RegisterScriptFactoriesManagedOnly();",
            source);
    }

    [Fact]
    public void BehaviourRegistrationGenerator_EntryBootstrap_ReportsUnwovenReferencedGameAssembly()
    {
        MetadataReference engine = FakeEngineReference();
        MetadataReference library = CompileReference(
            "OutsideLib",
            """
            namespace OutsideLib
            {
                public class Ghost : Acacia.Engine.AcaciaScript { }
            }
            """,
            engine);

        SyntaxTree tree = CSharpSyntaxTree.ParseText("""
            namespace MyGame
            {
                public class Player : Acacia.Engine.AcaciaScript { }
            }
            """);
        List<MetadataReference> references = CoreReferencesWithoutEngine();
        references.Add(engine);
        references.Add(library);
        CSharpCompilation compilation = CSharpCompilation.Create(
            "MyGame",
            new[] { tree },
            references,
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary));

        var optionsProvider = new TestAnalyzerConfigOptionsProvider(
            new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase)
            {
                ["build_property.AcaciaGameAssembly"] = "true",
                ["build_property.AcaciaEntryAssembly"] = "true",
            });

        GeneratorDriver driver = CSharpGeneratorDriver.Create(
            new[] { new BehaviourRegistrationGenerator().AsSourceGenerator() },
            optionsProvider: optionsProvider);
        driver = driver.RunGeneratorsAndUpdateCompilation(compilation, out _, out var diagnostics);

        Diagnostic outsideRoot = Assert.Single(diagnostics, d => d.Id == "ACACIA006");
        Assert.Contains("OutsideLib", outsideRoot.GetMessage());
    }

    [Fact]
    public void BehaviourRegistrationGenerator_RegistersPartialRuntimeScriptsByWorldName()
    {
        const string userCode = """
            using Acacia.Engine;

            namespace MyGame
            {
                public partial class Player : AcaciaScript, IUpdate
                {
                    public void Update() {}
                }
            }
            """;

        SyntaxTree tree = CSharpSyntaxTree.ParseText(userCode);
        MetadataReference[] references = PlatformReferences();
        CSharpCompilation compilation = CSharpCompilation.Create(
            "BehaviourRegistrationGeneratorRuntimeNameTest",
            new[] { tree },
            references,
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary));

        GeneratorDriver driver = CSharpGeneratorDriver.Create(
            new[] { new BehaviourRegistrationGenerator().AsSourceGenerator() });
        driver = driver.RunGeneratorsAndUpdateCompilation(compilation, out Compilation outputCompilation, out var diagnostics);

        Assert.DoesNotContain(diagnostics, d => d.Severity == DiagnosticSeverity.Error);
        Assert.DoesNotContain(outputCompilation.GetDiagnostics(), d => d.Severity == DiagnosticSeverity.Error);

        GeneratorRunResult result = Assert.Single(driver.GetRunResult().Results);
        GeneratedSourceResult registration = Assert.Single(
            result.GeneratedSources,
            s => s.HintName == "ScriptRegistration.g.cs");
        string registrationSource = registration.SourceText.ToString();
        Assert.Contains("ScriptRuntime.RegisterManagedScriptFactory<global::MyGame.Player>", registrationSource);
        Assert.Contains(", \"MyGame.Player\",", registrationSource);
        Assert.DoesNotContain(", \"Player\",", registrationSource);

        GeneratedSourceResult factory = Assert.Single(
            result.GeneratedSources,
            s => s.HintName == "ScriptFactory.g.cs");
        string factorySource = factory.SourceText.ToString();
        Assert.Contains("case \"MyGame.Player\":", factorySource);
        Assert.DoesNotContain("case \"Player\":", factorySource);
    }

    [Fact]
    public void BehaviourRegistrationGenerator_WovenString_SkipsSyncAndSerializerButKeepsManifest()
    {
        // A serialized string is woven into a native-storage-backed property (its
        // value lives in DynamicScriptFields and survives an ALC hot-reload there),
        // so the generator must (a) keep its manifest entry as a dynamic scalar with
        // valueTag 13, (b) NOT emit per-frame sync for it — re-syncing would advance
        // its change stamp every tick and defeat the read cache — and (c) NOT persist
        // it through the managed serializer, which would fight the authoritative
        // native value on restore. A sibling Dictionary<string,int> stays fully synced
        // and serialized, proving the skip is targeted at strings, not blanket (unlike
        // arrays and List<T>, dictionaries are not yet woven).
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

        SyntaxTree tree = CSharpSyntaxTree.ParseText(userCode);
        MetadataReference[] references = PlatformReferences();
        CSharpCompilation compilation = CSharpCompilation.Create(
            "BehaviourRegistrationGeneratorWovenStringTest",
            new[] { tree },
            references,
            // The generated collection sync uses unsafe blocks, just like a real
            // game build (which compiles with /unsafe).
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary).WithAllowUnsafe(true));

        GeneratorDriver driver = CSharpGeneratorDriver.Create(
            new[] { new BehaviourRegistrationGenerator().AsSourceGenerator() });
        driver = driver.RunGeneratorsAndUpdateCompilation(compilation, out Compilation outputCompilation, out var diagnostics);

        Assert.DoesNotContain(diagnostics, d => d.Severity == DiagnosticSeverity.Error);
        Assert.DoesNotContain(outputCompilation.GetDiagnostics(), d => d.Severity == DiagnosticSeverity.Error);

        GeneratorRunResult result = Assert.Single(driver.GetRunResult().Results);

        // (a) The ECS field manifest keeps the string as a dynamic scalar (kind 0)
        // with the dynamic-string value tag 13, so the weaver and native side learn
        // to weave and store it.
        GeneratedSourceResult manifest = Assert.Single(
            result.GeneratedSources,
            s => s.HintName == "GeneratedEcsFieldManifest.g.cs");
        // The manifest JSON is embedded as a verbatim C# literal (quotes doubled);
        // un-double them to assert against the plain JSON.
        string manifestJson = manifest.SourceText.ToString().Replace("\"\"", "\"");
        Assert.Contains(
            "\"name\":\"Message\",\"kind\":0,\"elementTag\":0,\"keyTag\":0,\"valueTag\":13",
            manifestJson);
        Assert.Contains("\"name\":\"Scores\"", manifestJson);

        // (b) The per-frame sync closures cover the List but never the woven string.
        GeneratedSourceResult sync = Assert.Single(
            result.GeneratedSources,
            s => s.HintName == "ScriptSync.g.cs");
        string syncSource = sync.SourceText.ToString();
        Assert.Contains("Scores", syncSource);
        Assert.DoesNotContain("Message", syncSource);

        // (c) The managed serializer persists the List but never the woven string.
        GeneratedSourceResult serializer = Assert.Single(
            result.GeneratedSources,
            s => s.HintName == "ScriptSerializer.g.cs");
        string serializerSource = serializer.SourceText.ToString();
        Assert.Contains("Scores", serializerSource);
        Assert.DoesNotContain("Message", serializerSource);
    }

    [Fact]
    public void BehaviourRegistrationGenerator_WovenArray_SkipsSyncAndSerializerButKeepsManifest()
    {
        // A single-dimension array of a supported scalar element is woven into native
        // storage exactly like a string: its elements live in DynamicScriptFields and
        // are read/written element-wise through native accessors. The generator must
        // therefore (a) keep its manifest entry as a dynamic array (kind 1) carrying
        // its element tag, (b) NOT emit per-frame sync for it — re-syncing would
        // advance its change stamp every tick — and (c) NOT persist it through the
        // managed serializer, which would fight the authoritative native value on
        // restore. A sibling Dictionary<string,int> stays fully synced and serialized,
        // proving the skip is targeted at woven collections, not a blanket exclusion of
        // all collections (dictionaries are not yet woven).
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

        SyntaxTree tree = CSharpSyntaxTree.ParseText(userCode);
        MetadataReference[] references = PlatformReferences();
        CSharpCompilation compilation = CSharpCompilation.Create(
            "BehaviourRegistrationGeneratorWovenArrayTest",
            new[] { tree },
            references,
            // The generated collection sync uses unsafe blocks, just like a real
            // game build (which compiles with /unsafe).
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary).WithAllowUnsafe(true));

        GeneratorDriver driver = CSharpGeneratorDriver.Create(
            new[] { new BehaviourRegistrationGenerator().AsSourceGenerator() });
        driver = driver.RunGeneratorsAndUpdateCompilation(compilation, out Compilation outputCompilation, out var diagnostics);

        Assert.DoesNotContain(diagnostics, d => d.Severity == DiagnosticSeverity.Error);
        Assert.DoesNotContain(outputCompilation.GetDiagnostics(), d => d.Severity == DiagnosticSeverity.Error);

        GeneratorRunResult result = Assert.Single(driver.GetRunResult().Results);

        // (a) The ECS field manifest keeps the array as a dynamic array (kind 1) with
        // the int element tag (1), so the weaver and native side learn to weave and
        // store it.
        GeneratedSourceResult manifest = Assert.Single(
            result.GeneratedSources,
            s => s.HintName == "GeneratedEcsFieldManifest.g.cs");
        string manifestJson = manifest.SourceText.ToString().Replace("\"\"", "\"");
        Assert.Contains(
            "\"name\":\"Numbers\",\"kind\":1,\"elementTag\":1,\"keyTag\":0,\"valueTag\":0",
            manifestJson);
        Assert.Contains("\"name\":\"Scores\"", manifestJson);

        // (b) The per-frame sync closures cover the List but never the woven array.
        GeneratedSourceResult sync = Assert.Single(
            result.GeneratedSources,
            s => s.HintName == "ScriptSync.g.cs");
        string syncSource = sync.SourceText.ToString();
        Assert.Contains("Scores", syncSource);
        Assert.DoesNotContain("Numbers", syncSource);

        // (c) The managed serializer persists the List but never the woven array.
        GeneratedSourceResult serializer = Assert.Single(
            result.GeneratedSources,
            s => s.HintName == "ScriptSerializer.g.cs");
        string serializerSource = serializer.SourceText.ToString();
        Assert.Contains("Scores", serializerSource);
        Assert.DoesNotContain("Numbers", serializerSource);
    }

    [Fact]
    public void BehaviourRegistrationGenerator_WovenList_SkipsSyncAndSerializerButKeepsManifest()
    {
        // A List<T> of a supported scalar element is woven into native storage exactly
        // like a single-dimension array: its elements live in DynamicScriptFields and
        // are read/written element-wise through the live AcaciaScriptList<T> view. The
        // generator must therefore (a) keep its manifest entry as a dynamic list
        // (kind 2) carrying its element tag, (b) NOT emit per-frame sync for it —
        // re-syncing would advance its change stamp every tick — and (c) NOT persist it
        // through the managed serializer, which would fight the authoritative native
        // value on restore. A sibling Dictionary<string,int> stays fully synced and
        // serialized, proving the skip is targeted at the woven list, not a blanket
        // exclusion of collections.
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

        SyntaxTree tree = CSharpSyntaxTree.ParseText(userCode);
        MetadataReference[] references = PlatformReferences();
        CSharpCompilation compilation = CSharpCompilation.Create(
            "BehaviourRegistrationGeneratorWovenListTest",
            new[] { tree },
            references,
            // The generated collection sync uses unsafe blocks, just like a real
            // game build (which compiles with /unsafe).
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary).WithAllowUnsafe(true));

        GeneratorDriver driver = CSharpGeneratorDriver.Create(
            new[] { new BehaviourRegistrationGenerator().AsSourceGenerator() });
        driver = driver.RunGeneratorsAndUpdateCompilation(compilation, out Compilation outputCompilation, out var diagnostics);

        Assert.DoesNotContain(diagnostics, d => d.Severity == DiagnosticSeverity.Error);
        Assert.DoesNotContain(outputCompilation.GetDiagnostics(), d => d.Severity == DiagnosticSeverity.Error);

        GeneratorRunResult result = Assert.Single(driver.GetRunResult().Results);

        // (a) The ECS field manifest keeps the list as a dynamic list (kind 2) with the
        // int element tag (1), so the weaver and native side learn to weave and store it.
        GeneratedSourceResult manifest = Assert.Single(
            result.GeneratedSources,
            s => s.HintName == "GeneratedEcsFieldManifest.g.cs");
        string manifestJson = manifest.SourceText.ToString().Replace("\"\"", "\"");
        Assert.Contains(
            "\"name\":\"Numbers\",\"kind\":2,\"elementTag\":1,\"keyTag\":0,\"valueTag\":0",
            manifestJson);
        Assert.Contains("\"name\":\"Scores\"", manifestJson);

        // (b) The per-frame sync closures cover the Dictionary but never the woven list.
        GeneratedSourceResult sync = Assert.Single(
            result.GeneratedSources,
            s => s.HintName == "ScriptSync.g.cs");
        string syncSource = sync.SourceText.ToString();
        Assert.Contains("Scores", syncSource);
        Assert.DoesNotContain("Numbers", syncSource);

        // (c) The managed serializer persists the Dictionary but never the woven list.
        GeneratedSourceResult serializer = Assert.Single(
            result.GeneratedSources,
            s => s.HintName == "ScriptSerializer.g.cs");
        string serializerSource = serializer.SourceText.ToString();
        Assert.Contains("Scores", serializerSource);
        Assert.DoesNotContain("Numbers", serializerSource);
    }

    [Fact]
    public void BehaviourRegistrationGenerator_WovenRefElementArrays_KeepManifestTagsAndSkipSyncAndSerializer()
    {
        // An array whose element is an AssetRef<T> (tag 17), a Node, or a Component
        // (tag 18) is a reference-element collection: each element is a 16-byte GUID
        // stored in DynamicScriptFields and resolved per access through the woven
        // accessors, exactly like a fixed reference field. The generator must (a) keep
        // each manifest entry as a dynamic array (kind 1) carrying the reference element
        // tag, and (b)/(c) NOT sync or serialize them -- native storage is authoritative.
        // A sibling Dictionary<string,int> stays fully synced and serialized.
        const string userCode = """
            using System.Collections.Generic;
            using Acacia.Engine;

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

        SyntaxTree tree = CSharpSyntaxTree.ParseText(userCode);
        MetadataReference[] references = PlatformReferences();
        CSharpCompilation compilation = CSharpCompilation.Create(
            "BehaviourRegistrationGeneratorWovenRefArrayTest",
            new[] { tree },
            references,
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary).WithAllowUnsafe(true));

        GeneratorDriver driver = CSharpGeneratorDriver.Create(
            new[] { new BehaviourRegistrationGenerator().AsSourceGenerator() });
        driver = driver.RunGeneratorsAndUpdateCompilation(compilation, out Compilation outputCompilation, out var diagnostics);

        Assert.DoesNotContain(diagnostics, d => d.Severity == DiagnosticSeverity.Error);
        Assert.DoesNotContain(outputCompilation.GetDiagnostics(), d => d.Severity == DiagnosticSeverity.Error);

        GeneratorRunResult result = Assert.Single(driver.GetRunResult().Results);

        GeneratedSourceResult manifest = Assert.Single(
            result.GeneratedSources,
            s => s.HintName == "GeneratedEcsFieldManifest.g.cs");
        string manifestJson = manifest.SourceText.ToString().Replace("\"\"", "\"");
        Assert.Contains(
            "\"name\":\"Assets\",\"kind\":1,\"elementTag\":17,\"keyTag\":0,\"valueTag\":0",
            manifestJson);
        Assert.Contains(
            "\"name\":\"Nodes\",\"kind\":1,\"elementTag\":18,\"keyTag\":0,\"valueTag\":0",
            manifestJson);
        Assert.Contains(
            "\"name\":\"Cameras\",\"kind\":1,\"elementTag\":18,\"keyTag\":0,\"valueTag\":0",
            manifestJson);
        Assert.Contains("\"name\":\"Scores\"", manifestJson);

        GeneratedSourceResult sync = Assert.Single(
            result.GeneratedSources,
            s => s.HintName == "ScriptSync.g.cs");
        string syncSource = sync.SourceText.ToString();
        Assert.Contains("Scores", syncSource);
        Assert.DoesNotContain("Assets", syncSource);
        Assert.DoesNotContain("Nodes", syncSource);
        Assert.DoesNotContain("Cameras", syncSource);

        GeneratedSourceResult serializer = Assert.Single(
            result.GeneratedSources,
            s => s.HintName == "ScriptSerializer.g.cs");
        string serializerSource = serializer.SourceText.ToString();
        Assert.Contains("Scores", serializerSource);
        Assert.DoesNotContain("Assets", serializerSource);
        Assert.DoesNotContain("Nodes", serializerSource);
        Assert.DoesNotContain("Cameras", serializerSource);
    }

    [Fact]
    public void BehaviourRegistrationGenerator_WovenRefElementLists_KeepManifestTagsAndSkipSyncAndSerializer()
    {
        // The List<T> counterpart of the reference-element array case: a
        // List<AssetRef<T>> (tag 17), List<Node>, or List<Component> (tag 18) is a woven
        // reference-element collection. The generator keeps each manifest entry as a
        // dynamic list (kind 2) carrying the reference element tag, and skips both sync
        // and serialization; a sibling Dictionary stays fully synced and serialized.
        const string userCode = """
            using System.Collections.Generic;
            using Acacia.Engine;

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

        SyntaxTree tree = CSharpSyntaxTree.ParseText(userCode);
        MetadataReference[] references = PlatformReferences();
        CSharpCompilation compilation = CSharpCompilation.Create(
            "BehaviourRegistrationGeneratorWovenRefListTest",
            new[] { tree },
            references,
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary).WithAllowUnsafe(true));

        GeneratorDriver driver = CSharpGeneratorDriver.Create(
            new[] { new BehaviourRegistrationGenerator().AsSourceGenerator() });
        driver = driver.RunGeneratorsAndUpdateCompilation(compilation, out Compilation outputCompilation, out var diagnostics);

        Assert.DoesNotContain(diagnostics, d => d.Severity == DiagnosticSeverity.Error);
        Assert.DoesNotContain(outputCompilation.GetDiagnostics(), d => d.Severity == DiagnosticSeverity.Error);

        GeneratorRunResult result = Assert.Single(driver.GetRunResult().Results);

        GeneratedSourceResult manifest = Assert.Single(
            result.GeneratedSources,
            s => s.HintName == "GeneratedEcsFieldManifest.g.cs");
        string manifestJson = manifest.SourceText.ToString().Replace("\"\"", "\"");
        Assert.Contains(
            "\"name\":\"Assets\",\"kind\":2,\"elementTag\":17,\"keyTag\":0,\"valueTag\":0",
            manifestJson);
        Assert.Contains(
            "\"name\":\"Nodes\",\"kind\":2,\"elementTag\":18,\"keyTag\":0,\"valueTag\":0",
            manifestJson);
        Assert.Contains(
            "\"name\":\"Cameras\",\"kind\":2,\"elementTag\":18,\"keyTag\":0,\"valueTag\":0",
            manifestJson);
        Assert.Contains("\"name\":\"Scores\"", manifestJson);

        GeneratedSourceResult sync = Assert.Single(
            result.GeneratedSources,
            s => s.HintName == "ScriptSync.g.cs");
        string syncSource = sync.SourceText.ToString();
        Assert.Contains("Scores", syncSource);
        Assert.DoesNotContain("Assets", syncSource);
        Assert.DoesNotContain("Nodes", syncSource);
        Assert.DoesNotContain("Cameras", syncSource);

        GeneratedSourceResult serializer = Assert.Single(
            result.GeneratedSources,
            s => s.HintName == "ScriptSerializer.g.cs");
        string serializerSource = serializer.SourceText.ToString();
        Assert.Contains("Scores", serializerSource);
        Assert.DoesNotContain("Assets", serializerSource);
        Assert.DoesNotContain("Nodes", serializerSource);
        Assert.DoesNotContain("Cameras", serializerSource);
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
    }

    [Fact]
    public void BehaviourRegistrationGenerator_RegistersSealedRuntimeScriptsByWorldName()
    {
        const string userCode = """
            using Acacia.Engine;

            namespace MyGame
            {
                public sealed class Player : AcaciaScript, IUpdate
                {
                    public void Update() {}
                }
            }
            """;

        SyntaxTree tree = CSharpSyntaxTree.ParseText(userCode);
        MetadataReference[] references = PlatformReferences();
        CSharpCompilation compilation = CSharpCompilation.Create(
            "BehaviourRegistrationGeneratorRuntimeNameTest",
            new[] { tree },
            references,
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary));

        GeneratorDriver driver = CSharpGeneratorDriver.Create(
            new[] { new BehaviourRegistrationGenerator().AsSourceGenerator() });
        driver = driver.RunGeneratorsAndUpdateCompilation(compilation, out Compilation outputCompilation, out var diagnostics);

        Assert.DoesNotContain(diagnostics, d => d.Severity == DiagnosticSeverity.Error);
        Assert.DoesNotContain(outputCompilation.GetDiagnostics(), d => d.Severity == DiagnosticSeverity.Error);

        GeneratorRunResult result = Assert.Single(driver.GetRunResult().Results);
        GeneratedSourceResult registration = Assert.Single(
            result.GeneratedSources,
            s => s.HintName == "ScriptRegistration.g.cs");
        GeneratedSourceResult factory = Assert.Single(
            result.GeneratedSources,
            s => s.HintName == "ScriptFactory.g.cs");

        string registrationSource = registration.SourceText.ToString();
        string factorySource = factory.SourceText.ToString();

        Assert.Contains("ScriptRuntime.RegisterManagedScriptFactory<global::MyGame.Player>", registrationSource);
        Assert.Contains(", \"MyGame.Player\",", registrationSource);
        Assert.DoesNotContain(", \"Player\",", registrationSource);
        Assert.Contains("case \"MyGame.Player\":", factorySource);
        Assert.DoesNotContain("case \"Player\":", factorySource);
    }

    [Fact]
    public void BehaviourRegistrationGenerator_RequireComponent_UsesNativeDescriptorKeysForRenamedWrappers()
    {
        const string userCode = """
            using Acacia.Engine;

            namespace MyGame
            {
                [RequireComponent(typeof(ParticleSystem3D))]
                [RequireComponent(typeof(NavMeshAgent3D))]
                [RequireComponent(typeof(NavMeshSurface3D))]
                [RequireComponent(typeof(NavMeshObstacle3D))]
                [RequireComponent(typeof(BoxCollider3D))]
                [RequireComponent(typeof(CircleCollider2D))]
                [RequireComponent(typeof(SkinnedMeshRenderer3D))]
                [RequireComponent(typeof(Decal3D))]
                [RequireComponent(typeof(ParticleSystem2D))]
                [RequireComponent(typeof(ParticleSystemRenderer3D))]
                public sealed partial class RequiresNativeWrappers : AcaciaScript
                {
                }
            }
            """;

        SyntaxTree tree = CSharpSyntaxTree.ParseText(userCode);
        MetadataReference[] references = PlatformReferences();
        CSharpCompilation compilation = CSharpCompilation.Create(
            "BehaviourRegistrationGeneratorRequireComponentTest",
            new[] { tree },
            references,
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary));

        GeneratorDriver driver = CSharpGeneratorDriver.Create(
            new[] { new BehaviourRegistrationGenerator().AsSourceGenerator() });
        driver = driver.RunGeneratorsAndUpdateCompilation(compilation, out Compilation outputCompilation, out var diagnostics);

        Assert.DoesNotContain(diagnostics, d => d.Severity == DiagnosticSeverity.Error);
        Assert.DoesNotContain(outputCompilation.GetDiagnostics(), d => d.Severity == DiagnosticSeverity.Error);

        GeneratorRunResult result = Assert.Single(driver.GetRunResult().Results);
        string source = string.Join(
            "\n",
            result.GeneratedSources.Select(generated => generated.SourceText.ToString()));

        Assert.Contains("acacia.particles3d.ParticleSystem3D", source);
        Assert.Contains("acacia.navigation3d.NavMeshAgent", source);
        Assert.Contains("acacia.navigation3d.NavMeshSurface", source);
        Assert.Contains("acacia.navigation3d.NavMeshObstacle", source);
        Assert.Contains("acacia.physics3d.Collider3D", source);
        Assert.Contains("acacia.physics2d.Collider2D", source);
        Assert.Contains("acacia.render3d.SkinnedMeshRenderer3D", source);
        Assert.Contains("acacia.render3d.Decal3D", source);
        Assert.Contains("acacia.particles2d.ParticleSystem2D", source);
        Assert.DoesNotContain("acacia.render3d.ParticleSystem3D", source);
        Assert.DoesNotContain("acacia.component.ParticleSystemRenderer3D", source);
        Assert.DoesNotContain("acacia.component.NavMeshAgent3D", source);
        Assert.DoesNotContain("acacia.component.NavMeshSurface3D", source);
        Assert.DoesNotContain("acacia.component.NavMeshObstacle3D", source);
        Assert.DoesNotContain("acacia.component.BoxCollider3D", source);
        Assert.DoesNotContain("acacia.component.CircleCollider2D", source);
        Assert.DoesNotContain("acacia.component.SkinnedMeshRenderer3D", source);
        Assert.DoesNotContain("acacia.component.Decal3D", source);
        Assert.DoesNotContain("acacia.component.ParticleSystem2D", source);
    }

    [Fact]
    public void RequireComponent_CustomNamesMatchingInternalDescriptors_AreNotSpecialMapped()
    {
        const string userCode = """
            using Acacia.Engine;

            namespace MyGame
            {
                public sealed class LocalTransform3D : Component {}
                public sealed class LocalTransform2D : Component {}
                public sealed class GlobalTransform3D : Component {}
                public sealed class Layers : Component {}
                public sealed class Parent : Component {}
                public sealed class Children : Component {}
                public sealed class Name : Component {}
                public sealed class GameTag : Component {}
                public sealed class Disabled : Component {}
                public sealed class DisabledByParent : Component {}
                public sealed class ParticleEmitter : Component {}
                public sealed class ParticleEmitter2D : Component {}
                public sealed class SpriteRenderer : Component {}
                public sealed class Tilemap : Component {}
                public sealed class ColliderProps : Component {}
                public sealed class ColliderProps2D : Component {}
                public sealed class NavMeshAgent : Component {}
                public sealed class NavMeshSurface : Component {}
                public sealed class NavMeshObstacle : Component {}

                [RequireComponent(typeof(LocalTransform3D))]
                [RequireComponent(typeof(LocalTransform2D))]
                [RequireComponent(typeof(GlobalTransform3D))]
                [RequireComponent(typeof(Layers))]
                [RequireComponent(typeof(Parent))]
                [RequireComponent(typeof(Children))]
                [RequireComponent(typeof(Name))]
                [RequireComponent(typeof(GameTag))]
                [RequireComponent(typeof(Disabled))]
                [RequireComponent(typeof(DisabledByParent))]
                [RequireComponent(typeof(ParticleEmitter))]
                [RequireComponent(typeof(ParticleEmitter2D))]
                [RequireComponent(typeof(SpriteRenderer))]
                [RequireComponent(typeof(Tilemap))]
                [RequireComponent(typeof(ColliderProps))]
                [RequireComponent(typeof(ColliderProps2D))]
                [RequireComponent(typeof(NavMeshAgent))]
                [RequireComponent(typeof(NavMeshSurface))]
                [RequireComponent(typeof(NavMeshObstacle))]
                public sealed partial class RequiresCustomNames : AcaciaScript
                {
                }
            }
            """;

        SyntaxTree tree = CSharpSyntaxTree.ParseText(userCode);
        MetadataReference[] references = PlatformReferences();
        CSharpCompilation compilation = CSharpCompilation.Create(
            "BehaviourRegistrationGeneratorRequireComponentCustomNamesTest",
            new[] { tree },
            references,
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary));

        GeneratorDriver driver = CSharpGeneratorDriver.Create(
            new[] { new BehaviourRegistrationGenerator().AsSourceGenerator() });
        driver = driver.RunGeneratorsAndUpdateCompilation(compilation, out Compilation outputCompilation, out var diagnostics);

        Assert.DoesNotContain(diagnostics, d => d.Severity == DiagnosticSeverity.Error);
        Assert.DoesNotContain(outputCompilation.GetDiagnostics(), d => d.Severity == DiagnosticSeverity.Error);

        GeneratorRunResult result = Assert.Single(driver.GetRunResult().Results);
        string source = string.Join(
            "\n",
            result.GeneratedSources.Select(generated => generated.SourceText.ToString()));

        string[] customNames =
        {
            "LocalTransform3D",
            "LocalTransform2D",
            "GlobalTransform3D",
            "Layers",
            "Parent",
            "Children",
            "Name",
            "GameTag",
            "Disabled",
            "DisabledByParent",
            "ParticleEmitter",
            "ParticleEmitter2D",
            "SpriteRenderer",
            "Tilemap",
            "ColliderProps",
            "ColliderProps2D",
            "NavMeshAgent",
            "NavMeshSurface",
            "NavMeshObstacle",
        };

        foreach (string name in customNames)
            Assert.Contains($"acacia.component.{name}", source);

        string[] removedMappings =
        {
            "acacia.core.GlobalTransform3D",
            "acacia.core.Layers",
            "acacia.core.Parent",
            "acacia.core.Children",
            "acacia.core.Name",
            "acacia.core.GameTag",
            "acacia.core.Disabled",
            "acacia.core.DisabledByParent",
            "acacia.render2d.Tilemap",
            "acacia.physics3d.ColliderProps",
            "acacia.physics2d.ColliderProps2D",
        };

        foreach (string mapping in removedMappings)
            Assert.DoesNotContain(mapping, source);
    }

    [Fact]
    public void PersistenceGenerator_EmitsDirectCodecsWithoutRuntimeReflection()
    {
        const string userCode = """
            using Acacia.Engine.Persistence;

            namespace MyGame
            {
                [Options]
                public partial class GameOptions
                {
                    public float MasterVolume { get; set; } = 1.0f;
                    public int QualityLevel { get; set; } = 2;
                }

                [System.Serializable]
                public class PlayerStats
                {
                    public int Health { get; set; } = 100;
                    public double Xp { get; set; }
                }

                public class PlayerSave
                {
                    public string CurrentLevel { get; set; } = "";
                    public int[] UnlockedAchievements { get; set; } = System.Array.Empty<int>();
                    public PlayerStats Stats { get; set; } = new PlayerStats();
                }

                public static class Boot
                {
                    public static void Register()
                    {
                        SaveSystem.Register<PlayerSave>(2);
                        SaveSystem.Write(0, new PlayerSave());
                        _ = SaveSystem.Read<PlayerSave>(0);
                        _ = SaveSystem.ReadOrDefault<PlayerSave>(0);
                    }
                }
            }
            """;

        SyntaxTree tree = CSharpSyntaxTree.ParseText(userCode);
        MetadataReference[] references = PlatformReferences();
        CSharpCompilation compilation = CSharpCompilation.Create(
            "PersistenceGeneratorTest",
            new[] { tree },
            references,
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary));

        GeneratorDriver driver = CSharpGeneratorDriver.Create(new PersistenceGenerator());
        driver = driver.RunGeneratorsAndUpdateCompilation(compilation, out Compilation outputCompilation, out var diagnostics);

        Assert.DoesNotContain(diagnostics, d => d.Severity == DiagnosticSeverity.Error);
        Assert.DoesNotContain(outputCompilation.GetDiagnostics(), d => d.Severity == DiagnosticSeverity.Error);

        GeneratorRunResult result = Assert.Single(driver.GetRunResult().Results);
        GeneratedSourceResult generated = Assert.Single(result.GeneratedSources);
        string source = generated.SourceText.ToString();

        Assert.Contains("PersistenceRegistry.RegisterOptions<global::MyGame.GameOptions>", source);
        Assert.Contains("PersistenceRegistry.RegisterSave<global::MyGame.PlayerSave>", source);
        Assert.Contains("new PersistenceTypeSchema(", source);
        Assert.Contains("PersistenceFieldKind.Float32", source);
        Assert.Contains("\"master_volume\"", source);
        Assert.Contains("\"unlocked_achievements\"", source);
        Assert.Contains("value.MasterVolume", source);
        Assert.Contains("value.Stats", source);
        Assert.DoesNotContain("System.Reflection", source);
        Assert.DoesNotContain("GetProperties", source);
        Assert.DoesNotContain("GetFields", source);
        Assert.DoesNotContain("GetProperty", source);
        Assert.DoesNotContain("GetField", source);
    }

    [Fact]
    public void PersistenceGenerator_ReportsUnsupportedFields()
    {
        const string userCode = """
            using System.Collections.Generic;
            using Acacia.Engine.Persistence;

            namespace MyGame
            {
                [Options]
                public partial class BadOptions
                {
                    public Dictionary<string, int> Values { get; set; } = new Dictionary<string, int>();
                }
            }
            """;

        GeneratorRunResult result = RunPersistenceGenerator(userCode, out Compilation outputCompilation, out var diagnostics);

        Assert.Contains(diagnostics.Concat(outputCompilation.GetDiagnostics()), d => d.Id == "ACAPERSIST001");
        Assert.Empty(result.GeneratedSources);
    }

    [Fact]
    public void PersistenceGenerator_RequiresSerializableNestedObjects()
    {
        const string userCode = """
            using Acacia.Engine.Persistence;

            namespace MyGame
            {
                public class Nested
                {
                    public int Value { get; set; }
                }

                [Options]
                public partial class BadOptions
                {
                    public Nested Nested { get; set; } = new Nested();
                }
            }
            """;

        GeneratorRunResult result = RunPersistenceGenerator(userCode, out Compilation outputCompilation, out var diagnostics);

        Assert.Contains(diagnostics.Concat(outputCompilation.GetDiagnostics()), d => d.Id == "ACAPERSIST003");
        Assert.Empty(result.GeneratedSources);
    }

    [Fact]
    public void PersistenceGenerator_ReportsInaccessibleOptionsTypes()
    {
        const string userCode = """
            using Acacia.Engine.Persistence;

            public static class Container
            {
                [Options]
                private sealed class HiddenOptions
                {
                    public int Value { get; set; }
                }
            }
            """;

        GeneratorRunResult result = RunPersistenceGenerator(userCode, out Compilation outputCompilation, out var diagnostics);

        Assert.Contains(diagnostics.Concat(outputCompilation.GetDiagnostics()), d => d.Id == "ACAPERSIST002");
        Assert.Empty(result.GeneratedSources);
    }

    [Fact]
    public void Bincode_RoundTripPrimitivesMatchesByteSequence()
    {
        // The encoder must produce byte-identical output to Rust's
        // bincode::serialize for the supported simple types. The reader is
        // the exact inverse.
        BincodeWriter w = new BincodeWriter(0);
        w.WriteU32(0x01020304);
        w.WriteF32(1.0f);
        w.WriteString("hi");
        w.WriteBool(true);
        w.WriteOptionTag(true);
        w.WriteI32(-1);

        byte[] bytes = w.ToArray();
        // Expected bytes:
        //   u32 0x01020304 -> 04 03 02 01 (LE)
        //   f32 1.0        -> 00 00 80 3F
        //   string "hi"    -> 02 00 00 00 00 00 00 00 68 69
        //   bool true      -> 01
        //   option(some)   -> 01
        //   i32 -1         -> FF FF FF FF
        Assert.Equal(new byte[]
        {
            0x04, 0x03, 0x02, 0x01,
            0x00, 0x00, 0x80, 0x3F,
            0x02, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x68, 0x69,
            0x01,
            0x01,
            0xFF, 0xFF, 0xFF, 0xFF,
        }, bytes);

        BincodeReader r = new BincodeReader(bytes);
        Assert.Equal(0x01020304U, r.ReadU32());
        Assert.Equal(1.0f, r.ReadF32());
        Assert.Equal("hi", r.ReadString());
        Assert.True(r.ReadBool());
        Assert.True(r.ReadOptionTag());
        Assert.Equal(-1, r.ReadI32());
        Assert.True(r.IsExhausted);
    }

    [Fact]
    public void Bincode_RejectsInvalidWriterInputs()
    {
        Assert.Throws<ArgumentNullException>(WriteNullString);
        Assert.Throws<ArgumentOutOfRangeException>(WriteNegativeSequenceLength);

        static void WriteNullString()
        {
            BincodeWriter w = new BincodeWriter(0);
            w.WriteString(null!);
        }

        static void WriteNegativeSequenceLength()
        {
            BincodeWriter w = new BincodeWriter(0);
            w.WriteSeqLen(-1);
        }
    }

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

    private static GeneratorRunResult RunNetworkingGenerator(
        string userCode,
        out Compilation outputCompilation,
        out ImmutableArray<Diagnostic> diagnostics)
    {
        SyntaxTree tree = CSharpSyntaxTree.ParseText(userCode);
        MetadataReference[] references = PlatformReferences();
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
