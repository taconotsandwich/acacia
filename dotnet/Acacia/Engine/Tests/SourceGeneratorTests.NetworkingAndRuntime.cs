using System.Collections.Immutable;
using Acacia.SourceGenerator;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;
using Xunit;
using XxHash3 = Acacia.Shared.XxHash3;

namespace Acacia.Engine.Tests;

public partial class SourceGeneratorTests
{
    [Fact]
    public void NetworkingGenerator_EmitsMessageTypeIdAndCodecs()
    {
        const string userCode = """
            using System.Collections.Generic;
            using Acacia.Engine;
            using Acacia.Engine.Networking;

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

        SyntaxTree tree = CSharpSyntaxTree.ParseText(
            userCode,
            cancellationToken: TestContext.Current.CancellationToken
        );
        MetadataReference[] references = PlatformReferences();
        CSharpCompilation compilation = CSharpCompilation.Create(
            "NetworkingGeneratorTest",
            new[] { tree },
            references,
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary, allowUnsafe: true)
        );

        GeneratorDriver driver = CSharpGeneratorDriver.Create(new NetworkingGenerator());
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
        GeneratedSourceResult generated = Assert.Single(result.GeneratedSources);
        string source = generated.SourceText.ToString();

        // MessageTypeId is the type id of the canonical type name.
        ulong requestFireHash = XxHash64.HashUtf8("MyGame.Combat.RequestFire");
        ulong chatMessageHash = XxHash64.HashUtf8("MyGame.Combat.ChatMessage");

        Assert.Contains($"public const ulong MessageTypeId = 0x{requestFireHash:X16}UL;", source);
        Assert.Contains($"public const ulong MessageTypeId = 0x{chatMessageHash:X16}UL;", source);
        Assert.Contains($"new MessageEntry(0x{requestFireHash:X16}UL, \"MyGame.Combat.RequestFire\", 2),", source);
        Assert.Contains("(global::Acacia.Engine.Networking.ChannelKind)2,", source);
        Assert.Contains("internal static class RequestFire_Net", source);
        Assert.Contains("internal static class ChatMessage_Net", source);
        Assert.Contains("public static byte[] Encode(in global::MyGame.Combat.RequestFire message)", source);
        Assert.Contains("public static global::MyGame.Combat.RequestFire Decode(ReadOnlySpan<byte> bytes)", source);
        Assert.Contains("if (!r.IsExhausted)", source);
        // String encoding uses postcard-compatible WriteString (varint byte length + UTF-8 bytes).
        Assert.Contains("w.WriteString(message.Text);", source);
        // List<int> encoding uses a postcard-compatible varint length prefix.
        Assert.Contains("w.WriteSeqLen(__c);", source);
        Assert.DoesNotContain("ReplicatedFieldEntry", source, StringComparison.Ordinal);
        Assert.DoesNotContain("NetworkIdentityRequiredScriptIds", source, StringComparison.Ordinal);
        Assert.DoesNotContain("MyGame.Player.PlayerState", source, StringComparison.Ordinal);
        // [ServerOnly] class is recorded so the runtime can mask callbacks on the wrong side.
        Assert.Contains("MyGame.Player.EnemyAI", source);
        Assert.Contains("public static byte ScriptSide(ulong scriptTypeId)", source);
        // The module initializer wires registration at assembly load.
        Assert.Contains("[ModuleInitializer]", source);
        Assert.Contains("NetworkRegistration.RegisterAll()", source);
    }

    /// <summary>
    /// The compilation is a game assembly that sees only what the engine makes public, so it builds only while
    /// every engine member the generated code calls is public.
    /// </summary>
    [Fact]
    public void NetworkingGenerator_MessagesAndRpcsCompileOutsideTheEngine()
    {
        const string userCode = """
            using Acacia.Engine;
            using Acacia.Engine.Networking;

            namespace MyGame
            {
                [NetMessage]
                public struct ChatMessage : INetMessage
                {
                    public string Text;
                }

                public sealed partial class Player : AcaciaScript
                {
                    [ServerRpc]
                    private void Fire(uint sequence) { }

                    [ClientRpc(RpcTarget.Owner)]
                    private void Hit(float damage) { }

                    public void Act(ConnectionId peer)
                    {
                        Network.Send(new ChatMessage { Text = "hi" }, peer);
                        Network.Broadcast(new ChatMessage { Text = "all" });
                        SendFire(1);
                        SendHit(2f);
                    }
                }
            }
            """;

        GeneratorRunResult result = RunNetworkingGenerator(
            userCode,
            out Compilation outputCompilation,
            out var diagnostics
        );

        Assert.Empty(diagnostics);
        Assert.DoesNotContain(outputCompilation.GetDiagnostics(TestContext.Current.CancellationToken), d =>
            d.Severity == DiagnosticSeverity.Error
        );
        string source = Assert.Single(result.GeneratedSources).SourceText.ToString();
        Assert.Contains(
            "global::Acacia.Engine.CompilerServices.NetTypeRegistry.Register<global::MyGame.ChatMessage>(",
            source
        );
        ulong fire = XxHash3.HashUtf8("MyGame::Player::Fire");
        ulong hit = XxHash3.HashUtf8("MyGame::Player::Hit");
        Assert.Contains(
            $"global::Acacia.Engine.CompilerServices.ScriptRpcSender.Send(this, 0x{fire:X16}UL, null, default, "
                + "__writer.ToArray());",
            source
        );
        Assert.Contains(
            $"global::Acacia.Engine.CompilerServices.ScriptRpcSender.Send(this, 0x{hit:X16}UL, "
                + "global::Acacia.Engine.Networking.RpcTarget.Owner, __recipient, __writer.ToArray());",
            source
        );
        // Messages are sent through Network.Send<T> and Network.Broadcast<T> alone.
        Assert.DoesNotContain("static uint Send(", source, StringComparison.Ordinal);
        Assert.DoesNotContain("static uint Broadcast(", source, StringComparison.Ordinal);
    }

    [Fact]
    public void NetworkingGenerator_RejectsClassNetMessages()
    {
        const string userCode = """
            using System.Collections.Generic;
            using Acacia.Engine;
            using Acacia.Engine.Networking;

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
            out var diagnostics
        );

        Assert.Contains(
            diagnostics.Concat(outputCompilation.GetDiagnostics(TestContext.Current.CancellationToken)),
            d => d.Id == "ACACIA105"
        );
        Assert.Empty(result.GeneratedSources);
    }

    [Fact]
    public void NetworkingGenerator_RejectsNetMessagesWithoutMarkerInterface()
    {
        const string userCode = """
            using Acacia.Engine;
            using Acacia.Engine.Networking;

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
            out var diagnostics
        );

        Assert.Contains(
            diagnostics.Concat(outputCompilation.GetDiagnostics(TestContext.Current.CancellationToken)),
            d => d.Id == "ACACIA106"
        );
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

        SyntaxTree tree = CSharpSyntaxTree.ParseText(
            userCode,
            cancellationToken: TestContext.Current.CancellationToken
        );
        MetadataReference[] references = PlatformReferences();
        CSharpCompilation compilation = CSharpCompilation.Create(
            "BehaviourRegistrationGeneratorBootstrapTest",
            new[] { tree },
            references,
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary)
        );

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
            }
        );

        GeneratorDriver driver = CSharpGeneratorDriver.Create(
            new[] { new BehaviourRegistrationGenerator().AsSourceGenerator() },
            optionsProvider: optionsProvider
        );
        driver = driver.RunGeneratorsAndUpdateCompilation(
            compilation,
            out _,
            out var diagnostics,
            TestContext.Current.CancellationToken
        );

        Assert.DoesNotContain(diagnostics, d => d.Severity == DiagnosticSeverity.Error);

        GeneratorRunResult result = Assert.Single(driver.GetRunResult().Results);
        GeneratedSourceResult bootstrap = Assert.Single(result.GeneratedSources, s =>
            s.HintName == "GeneratedRuntimeBootstrap.g.cs"
        );
        string source = bootstrap.SourceText.ToString();

        // The module initializer installs the per-assembly plugin import
        // resolver on the user game assembly.
        Assert.Contains("[System.Runtime.CompilerServices.ModuleInitializer]", source);
        Assert.Contains("ScriptBridge.InstallPluginResolver(typeof(GeneratedRuntimeBootstrap).Assembly);", source);
        Assert.Contains("public static uint NativeDispatchPacket(nint packetPtr, uint packetLen) =>", source);
        Assert.Contains("ScriptBridge.InvokeDispatchPacket(packetPtr, packetLen);", source);
        Assert.Contains("return ManagedAbi.Handshake;", source);
        foreach (
            string removed in new[]
            {
                "NativeOnReferencesCollected",
                "NativeOnCollision3D",
                "NativeOnTrigger3D",
                "NativeOnCollision2D",
                "NativeOnTrigger2D",
                "managed_on_collision_3d",
                "managed_on_trigger_3d",
                "managed_on_collision_2d",
                "managed_on_trigger_2d",
            }
        )
        {
            Assert.DoesNotContain(removed, source);
        }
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

        SyntaxTree tree = CSharpSyntaxTree.ParseText(
            userCode,
            cancellationToken: TestContext.Current.CancellationToken
        );
        MetadataReference[] references = PlatformReferences();
        CSharpCompilation compilation = CSharpCompilation.Create(
            "MyLib",
            new[] { tree },
            references,
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary)
        );

        // A referenced library game csproj sets AcaciaGameAssembly but NOT
        // AcaciaEntryAssembly: it must NOT emit the FFI bootstrap (that would be a
        // duplicate native export in the final link), only the public facade the
        // entry drives.
        var optionsProvider = new TestAnalyzerConfigOptionsProvider(
            new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase)
            {
                ["build_property.AcaciaGameAssembly"] = "true",
            }
        );

        GeneratorDriver driver = CSharpGeneratorDriver.Create(
            new[] { new BehaviourRegistrationGenerator().AsSourceGenerator() },
            optionsProvider: optionsProvider
        );
        driver = driver.RunGeneratorsAndUpdateCompilation(
            compilation,
            out _,
            out var diagnostics,
            TestContext.Current.CancellationToken
        );

        Assert.DoesNotContain(diagnostics, d => d.Severity == DiagnosticSeverity.Error);

        GeneratorRunResult result = Assert.Single(driver.GetRunResult().Results);
        Assert.DoesNotContain(result.GeneratedSources, s => s.HintName == "GeneratedRuntimeBootstrap.g.cs");

        GeneratedSourceResult facade = Assert.Single(result.GeneratedSources, s =>
            s.HintName == "AcaciaGeneratedModule.g.cs"
        );
        string source = facade.SourceText.ToString();
        Assert.Contains("namespace Acacia.Generated.Modules.", source);
        Assert.Contains("public static class AcaciaGeneratedModule", source);
        Assert.Contains("public static void RegisterScriptsForNativeHost()", source);
        Assert.Contains("global::Acacia.Engine.ScriptRegistration.RegisterAll();", source);
        Assert.Contains("public static void RegisterReferenceFactories()", source);
        Assert.Contains("global::Acacia.Engine.GeneratedReferenceFactoryRegistration.RegisterAll();", source);
    }

    [Fact]
    public void BehaviourRegistrationGenerator_ReferenceOnlyLibrary_EmitsEmptyParticipatingFacade()
    {
        const string userCode = """
            using System;

            namespace ReferenceOnlyLib;

            [Serializable]
            internal sealed class Payload
            {
            }
            """;

        CSharpCompilation compilation = CSharpCompilation.Create(
            "ReferenceOnlyLib",
            new[] { CSharpSyntaxTree.ParseText(userCode, cancellationToken: TestContext.Current.CancellationToken) },
            PlatformReferences(),
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary)
        );
        var optionsProvider = new TestAnalyzerConfigOptionsProvider(
            new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase)
            {
                ["build_property.AcaciaGameAssembly"] = "true",
            }
        );

        GeneratorDriver driver = CSharpGeneratorDriver.Create(
            new[] { new BehaviourRegistrationGenerator().AsSourceGenerator() },
            optionsProvider: optionsProvider
        );
        driver = driver.RunGeneratorsAndUpdateCompilation(
            compilation,
            out _,
            out ImmutableArray<Diagnostic> diagnostics,
            TestContext.Current.CancellationToken
        );

        Assert.DoesNotContain(diagnostics, diagnostic => diagnostic.Severity == DiagnosticSeverity.Error);
        GeneratorRunResult result = Assert.Single(driver.GetRunResult().Results);
        Assert.DoesNotContain(result.GeneratedSources, generated =>
            generated.HintName == "GeneratedRuntimeBootstrap.g.cs"
        );

        string factorySource = Assert
            .Single(result.GeneratedSources, generated => generated.HintName == "ReferenceFactoryRegistration.g.cs")
            .SourceText.ToString();
        Assert.Contains("internal static void RegisterAll()", factorySource, StringComparison.Ordinal);
        Assert.DoesNotContain("ScriptReferenceRuntime.RegisterFactory", factorySource, StringComparison.Ordinal);
        Assert.DoesNotContain("ReferenceOnlyLib.Payload", factorySource, StringComparison.Ordinal);

        string facadeSource = Assert
            .Single(result.GeneratedSources, generated => generated.HintName == "AcaciaGeneratedModule.g.cs")
            .SourceText.ToString();
        Assert.Contains("public static void RegisterReferenceFactories()", facadeSource);
        Assert.Contains(
            "global::Acacia.Engine.GeneratedReferenceFactoryRegistration.RegisterAll();",
            facadeSource,
            StringComparison.Ordinal
        );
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
                    public static void RegisterReferenceFactories() { }
                    public static void RegisterData() { }
                    public static void RegisterSerializers() { }
                    public static void RegisterInputLayouts() { }
                }
            }
            """,
            engine
        );

        SyntaxTree tree = CSharpSyntaxTree.ParseText(
            """
            namespace MyGame
            {
                public class Player : Acacia.Engine.AcaciaScript { }
            }
            """,
            cancellationToken: TestContext.Current.CancellationToken
        );
        List<MetadataReference> references = CoreReferencesWithoutEngine();
        references.Add(engine);
        references.Add(library);
        CSharpCompilation compilation = CSharpCompilation.Create(
            "MyGame",
            new[] { tree },
            references,
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary)
        );

        var optionsProvider = new TestAnalyzerConfigOptionsProvider(
            new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase)
            {
                ["build_property.AcaciaGameAssembly"] = "true",
                ["build_property.AcaciaEntryAssembly"] = "true",
            }
        );

        GeneratorDriver driver = CSharpGeneratorDriver.Create(
            new[] { new BehaviourRegistrationGenerator().AsSourceGenerator() },
            optionsProvider: optionsProvider
        );
        driver = driver.RunGeneratorsAndUpdateCompilation(
            compilation,
            out _,
            out var diagnostics,
            TestContext.Current.CancellationToken
        );

        Assert.DoesNotContain(diagnostics, d => d.Id == "ACACIA006");

        GeneratorRunResult result = Assert.Single(driver.GetRunResult().Results);
        GeneratedSourceResult bootstrap = Assert.Single(result.GeneratedSources, s =>
            s.HintName == "GeneratedRuntimeBootstrap.g.cs"
        );
        string source = bootstrap.SourceText.ToString();

        Assert.Contains(
            "global::Acacia.Generated.Modules.MyLib_abcdef01.AcaciaGeneratedModule.RegisterScriptsForNativeHost();",
            source
        );
        Assert.Contains(
            "global::Acacia.Generated.Modules.MyLib_abcdef01.AcaciaGeneratedModule.RegisterData();",
            source
        );
        Assert.Contains(
            "global::Acacia.Generated.Modules.MyLib_abcdef01.AcaciaGeneratedModule.RegisterSerializers();",
            source
        );
        Assert.Contains(
            "global::Acacia.Generated.Modules.MyLib_abcdef01.AcaciaGeneratedModule.RegisterScriptFactoriesManagedOnly()"
                + ";",
            source
        );
        Assert.Contains(
            "global::Acacia.Generated.Modules.MyLib_abcdef01.AcaciaGeneratedModule.RegisterReferenceFactories();",
            source
        );

        // The bootstrap reports its failure through the native export, not
        // the process environment.
        Assert.Contains("ManagedBootstrapError.Report(message);", source);
        Assert.DoesNotContain("ACACIA_MANAGED_BOOTSTRAP_ERROR", source);
        Assert.DoesNotContain("NativeProcessEnvironment", source);
        Assert.DoesNotContain("Environment.SetEnvironmentVariable", source);

        Assert.Equal(3, source.Split("GeneratedReferenceFactoryRegistration.RegisterAll();").Length - 1);
        Assert.Equal(
            3,
            source
                .Split(
                    "global::Acacia.Generated.Modules.MyLib_abcdef01.AcaciaGeneratedModule.RegisterReferenceFactories()"
                        + ";"
                )
                .Length - 1
        );
        int referenceFactoryRegistration = source.IndexOf(
            "GeneratedReferenceFactoryRegistration.RegisterAll();",
            StringComparison.Ordinal
        );
        int fieldMapValidation = source.IndexOf(
            "ScriptRuntime.LoadFieldMapForRegisteredScripts();",
            StringComparison.Ordinal
        );
        Assert.InRange(referenceFactoryRegistration, 0, fieldMapValidation - 1);
        int registrationBegin = source.IndexOf("ScriptRuntime.BeginScriptRegistration();", StringComparison.Ordinal);
        Assert.InRange(registrationBegin, 0, referenceFactoryRegistration - 1);
        int entryRegistration = source.IndexOf(
            "ScriptRegistration.RegisterAll();",
            registrationBegin,
            StringComparison.Ordinal
        );
        int moduleRegistration = source.IndexOf(
            "global::Acacia.Generated.Modules.MyLib_abcdef01.AcaciaGeneratedModule.RegisterScriptsForNativeHost();",
            entryRegistration,
            StringComparison.Ordinal
        );
        Assert.InRange(referenceFactoryRegistration, registrationBegin + 1, entryRegistration - 1);
        Assert.InRange(entryRegistration, registrationBegin + 1, moduleRegistration - 1);
        Assert.InRange(moduleRegistration, entryRegistration + 1, fieldMapValidation - 1);
        int managedOnly = source.IndexOf("private static void InitializeManagedOnly()", StringComparison.Ordinal);
        int managedReferenceFactories = source.IndexOf(
            "GeneratedReferenceFactoryRegistration.RegisterAll();",
            managedOnly,
            StringComparison.Ordinal
        );
        Assert.InRange(managedReferenceFactories, managedOnly + 1, source.Length - 1);
        Assert.DoesNotContain("ScriptRuntime.BeginManagedRegistration();", source);

        int browserBootstrap = source.IndexOf(
            "internal static int InitializeForAcaciaBrowserHostManaged()",
            StringComparison.Ordinal
        );
        int browserBegin = source.IndexOf(
            "ScriptRuntime.BeginScriptRegistration();",
            browserBootstrap,
            StringComparison.Ordinal
        );
        int browserReferenceFactories = source.IndexOf(
            "GeneratedReferenceFactoryRegistration.RegisterAll();",
            browserBegin,
            StringComparison.Ordinal
        );
        int browserScripts = source.IndexOf(
            "ScriptRegistration.RegisterAll();",
            browserReferenceFactories,
            StringComparison.Ordinal
        );
        int browserRegistrationCommit = source.IndexOf(
            "ScriptRuntime.CommitScriptRegistration();",
            browserScripts,
            StringComparison.Ordinal
        );
        Assert.InRange(browserBegin, browserBootstrap + 1, browserReferenceFactories - 1);
        Assert.InRange(browserReferenceFactories, browserBegin + 1, browserScripts - 1);
        Assert.InRange(browserScripts, browserReferenceFactories + 1, browserRegistrationCommit - 1);
        Assert.DoesNotContain("ScriptRuntime.LoadFieldMapForRegisteredScripts();", source[browserBootstrap..]);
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
            engine
        );

        SyntaxTree tree = CSharpSyntaxTree.ParseText(
            """
            namespace MyGame
            {
                public class Player : Acacia.Engine.AcaciaScript { }
            }
            """,
            cancellationToken: TestContext.Current.CancellationToken
        );
        List<MetadataReference> references = CoreReferencesWithoutEngine();
        references.Add(engine);
        references.Add(library);
        CSharpCompilation compilation = CSharpCompilation.Create(
            "MyGame",
            new[] { tree },
            references,
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary)
        );

        var optionsProvider = new TestAnalyzerConfigOptionsProvider(
            new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase)
            {
                ["build_property.AcaciaGameAssembly"] = "true",
                ["build_property.AcaciaEntryAssembly"] = "true",
            }
        );

        GeneratorDriver driver = CSharpGeneratorDriver.Create(
            new[] { new BehaviourRegistrationGenerator().AsSourceGenerator() },
            optionsProvider: optionsProvider
        );
        driver = driver.RunGeneratorsAndUpdateCompilation(
            compilation,
            out _,
            out var diagnostics,
            TestContext.Current.CancellationToken
        );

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

        SyntaxTree tree = CSharpSyntaxTree.ParseText(
            userCode,
            cancellationToken: TestContext.Current.CancellationToken
        );
        MetadataReference[] references = PlatformReferences();
        CSharpCompilation compilation = CSharpCompilation.Create(
            "BehaviourRegistrationGeneratorRuntimeNameTest",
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
        GeneratedSourceResult registration = Assert.Single(result.GeneratedSources, s =>
            s.HintName == "ScriptRegistration.g.cs"
        );
        string registrationSource = registration.SourceText.ToString();
        Assert.Contains("ScriptRuntime.RegisterManagedScriptFactory<global::MyGame.Player>", registrationSource);
        Assert.Contains(", \"MyGame.Player\",", registrationSource);
        Assert.DoesNotContain(", \"Player\",", registrationSource);

        GeneratedSourceResult factory = Assert.Single(result.GeneratedSources, s => s.HintName == "ScriptFactory.g.cs");
        string factorySource = factory.SourceText.ToString();
        Assert.Contains("case \"MyGame.Player\":", factorySource);
        Assert.DoesNotContain("case \"Player\":", factorySource);
    }
}
