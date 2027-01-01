using System.Collections.Immutable;
using System.Globalization;
using System.Numerics;
using System.Reflection;
using System.Runtime.Loader;
using Acacia.Engine.CompilerServices;
using Acacia.Engine.Input;
using Acacia.Engine.Networking;
using Acacia.Shared;
using Acacia.SourceGenerator;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;
using Xunit;

namespace Acacia.Engine.Tests;

public partial class SourceGeneratorTests
{
    private const string FrameRpcPath = "Game::Pilot::SubmitInput";

    private const string FrameRpcScript = """
using Acacia.Engine;
using Acacia.Engine.CompilerServices;
using Acacia.Engine.Networking;
using Demo;

namespace Game
{
    public sealed partial class Pilot : AcaciaScript
    {
        public PlayerControls.GameplayFrame Last { get; private set; }

        [ServerRpc(Predict = true)]
        private void SubmitInput(PlayerControls.GameplayFrame frame) => Last = frame;
    }

    public static class FrameEcho
    {
        public static byte[] Write(PlayerControls.GameplayFrame frame)
        {
            var writer = new PostcardWriter(64);
            frame.WriteRpc(ref writer);
            return writer.ToArray();
        }
    }
}
""";

    [Fact]
    public void GameplayFrameIsAValidServerRpcParameter()
    {
        Compilation output = RunInputAndNetworkingGenerators(
            FrameRpcScript,
            FixedStepAsset,
            out ImmutableArray<Diagnostic> diagnostics
        );

        Assert.DoesNotContain(diagnostics, d => d.Id == "ACASER001");
        Assert.DoesNotContain(diagnostics, d => d.Severity == DiagnosticSeverity.Error);
        Assert.DoesNotContain(output.GetDiagnostics(TestContext.Current.CancellationToken), d =>
            d.Severity == DiagnosticSeverity.Error
        );

        byte[] payload = GameplayFramePayload();

        var context = new AssemblyLoadContext(nameof(GameplayFrameIsAValidServerRpcParameter), isCollectible: true);
        try
        {
            Assembly assembly = context.LoadFromStream(new MemoryStream(EmitImage(output)));
            Type pilotType = assembly.GetType("Game.Pilot", throwOnError: true)!;
            var pilot = (IGeneratedScriptMethods)Activator.CreateInstance(pilotType)!;
            ulong methodId = XxHash3.HashUtf8(FrameRpcPath);
            pilot.InvokeScriptMethod(methodId, NetworkingIntegrationTests.RpcArguments(payload));

            PropertyInfo lastFrame = pilotType.GetProperty("Last")!;
            object frame = lastFrame.GetValue(pilot)!;
            T Member<T>(string name) => Assert.IsType<T>(frame.GetType().GetProperty(name)!.GetValue(frame));
            Assert.Equal(300u, Member<uint>("Tick"));
            Assert.Equal(new InputButtonState(false, 0, false), Member<InputButtonState>("Fixed"));
            Assert.Equal(new InputButtonState(true, 2, true), Member<InputButtonState>("Jump"));
            Assert.Equal(new Vector2(1f, -0.5f), Member<Vector2>("Move"));
            Assert.Equal(0.25f, Member<float>("Throttle"));

            // What the sender writes is what the receiver read.
            MethodInfo echo = assembly.GetType("Game.FrameEcho", throwOnError: true)!.GetMethod("Write")!;
            Assert.Equal(payload, Assert.IsType<byte[]>(echo.Invoke(null, new[] { frame })));

            var rejectingPilot = (IGeneratedScriptMethods)Activator.CreateInstance(pilotType)!;
            object? initialFrame = lastFrame.GetValue(rejectingPilot);
            byte[][] malformedPayloads = [payload[..^1], [.. payload, 0]];
            foreach (byte[] malformed in malformedPayloads)
            {
                byte[] arguments = NetworkingIntegrationTests.RpcArguments(malformed);
                Assert.Throws<InvalidOperationException>(() => rejectingPilot.InvokeScriptMethod(methodId, arguments));
                Assert.Equal(initialFrame, lastFrame.GetValue(rejectingPilot));
            }
        }
        finally
        {
            context.Unload();
        }

        // The frame's layout is part of the RPC's signature: peers whose
        // Gameplay maps differ disagree, while another map changes nothing.
        ulong signature = RpcSignature(output);
        Compilation withMenu = RunInputAndNetworkingGenerators(
            FrameRpcScript,
            FixedStepAsset
                + """

[maps.Menu.actions.Confirm]
type = "Button"
""",
            out _
        );
        Assert.Equal(signature, RpcSignature(withMenu));
        Compilation withCrouch = RunInputAndNetworkingGenerators(
            FrameRpcScript,
            FixedStepAsset
                + """

[maps.Gameplay.actions.Crouch]
type = "Button"
""",
            out _
        );
        Assert.NotEqual(signature, RpcSignature(withCrouch));
    }

    [Theory]
    [InlineData("PlayerControls.GameplayActions", "")]
    [InlineData("PlayerControls.MenuFrame", "")]
    [InlineData("PlayerControls.GameplayFrame", "[maps.Gameplay.actions.Look]\ntype = \"PassThrough\"\n")]
    public void InputTypeThatIsNotAFrameIsAnUnsupportedRpcParameter(string parameterType, string extraActions)
    {
        string script = $$"""
using Acacia.Engine;
using Acacia.Engine.Networking;
using Demo;

namespace Game
{
    public sealed partial class Pilot : AcaciaScript
    {
        [ServerRpc]
        private void SubmitInput({{parameterType}} frame) { }
    }
}
""";

        Compilation output = RunInputAndNetworkingGenerators(
            script,
            FixedStepAsset + "\n" + extraActions,
            out ImmutableArray<Diagnostic> diagnostics
        );

        Diagnostic unsupported = Assert.Single(diagnostics, d => d.Id == "ACASER001");
        Assert.Contains("Parameter 'frame' on '", unsupported.GetMessage(), StringComparison.Ordinal);
        Assert.DoesNotContain(output.SyntaxTrees, tree => tree.ToString().Contains("SendSubmitInput"));
    }

    private const string ServerFrameRpcScript = """
using System;
using Acacia.Engine;
using Acacia.Engine.CompilerServices;
using Acacia.Engine.Networking;
using Demo;

namespace Game
{
    public sealed partial class Pilot : AcaciaScript
    {
        public PlayerControls.GameplayFrame Last { get; private set; }

        [ServerRpc(Predict = true)]
        private void SubmitInput(PlayerControls.GameplayFrame frame) => Last = frame;
    }

    public static class ServerHost
    {
        public static string Receive(ulong methodId, byte[] arguments)
        {
            var pilot = new Pilot();
            ((IGeneratedScriptMethods)pilot).InvokeScriptMethod(methodId, arguments);
            PlayerControls.GameplayFrame frame = pilot.Last;
            return FormattableString.Invariant(
                $"{frame.Tick}|{frame.Fixed.PressCount}|{frame.Jump}|{frame.Move}|{frame.Throttle}");
        }
    }
}
""";

    [Fact]
    public void ServerBuildCompilesAndReceivesAFrameRpcWithoutTheControls()
    {
        CancellationToken cancellationToken = TestContext.Current.CancellationToken;
        string enginePath = Path.Combine(AppContext.BaseDirectory, "Fixtures", "Server", "Acacia.Engine.dll");
        var serverBuild = new CSharpParseOptions(preprocessorSymbols: ["ACACIA_SERVER"]);
        CSharpCompilation compilation = CSharpCompilation.Create(
            "ServerFrameRpcTest",
            [CSharpSyntaxTree.ParseText(ServerFrameRpcScript, serverBuild, cancellationToken: cancellationToken)],
            [.. TrustedPlatformReferences.Framework, MetadataReference.CreateFromFile(enginePath)],
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary, allowUnsafe: true)
        );
        Assert.Null(compilation.GetTypeByMetadataName("Acacia.Engine.Input.InputUser"));

        GeneratorDriver driver = CSharpGeneratorDriver.Create(
            [new InputActionsGenerator().AsSourceGenerator(), new NetworkingGenerator().AsSourceGenerator()],
            additionalTexts:
            [
                new InMemoryAdditionalText("/project/Assets/Input/PlayerControls.acaciadata", FixedStepAsset),
            ],
            parseOptions: serverBuild,
            optionsProvider: new TestAnalyzerConfigOptionsProvider(
                new Dictionary<string, string> { ["build_property.RootNamespace"] = "Demo" }
            )
        );
        driver.RunGeneratorsAndUpdateCompilation(
            compilation,
            out Compilation output,
            out ImmutableArray<Diagnostic> diagnostics,
            cancellationToken
        );

        Assert.Empty(diagnostics);
        Assert.DoesNotContain(output.GetDiagnostics(cancellationToken), d => d.Severity != DiagnosticSeverity.Hidden);
        // The asset's name holds its frames alone: no user, maps, actions or handlers.
        INamedTypeSymbol frames = Assert.IsAssignableFrom<INamedTypeSymbol>(
            output.GetTypeByMetadataName("Demo.PlayerControls")
        );
        Assert.True(frames.IsStatic);
        Assert.Equal("GameplayFrame", Assert.Single(frames.GetMembers()).Name);
        // Client and server agree on the RPC, so a client's frame reaches the server.
        Compilation client = RunInputAndNetworkingGenerators(FrameRpcScript, FixedStepAsset, out _);
        Assert.Equal(RpcSignature(client), RpcSignature(output));

        var load = new AssemblyLoadContext(
            nameof(ServerBuildCompilesAndReceivesAFrameRpcWithoutTheControls),
            isCollectible: true
        );
        try
        {
            load.LoadFromAssemblyPath(enginePath);
            Assembly assembly = load.LoadFromStream(new MemoryStream(EmitImage(output)));
            byte[] arguments = NetworkingIntegrationTests.RpcArguments(GameplayFramePayload());
            object? received = assembly
                .GetType("Game.ServerHost", throwOnError: true)!
                .GetMethod("Receive")!
                .Invoke(null, [XxHash3.HashUtf8(FrameRpcPath), arguments]);
            Assert.Equal(
                "300|0|InputButtonState(IsPressed: True, PressCount: 2, WasReleased: True)|<1, -0.5>|0.25",
                received
            );
        }
        finally
        {
            load.Unload();
        }
    }

    /// A GameplayFrame of FixedStepAsset as an RPC argument: the tick, then the frame's members by name:
    /// Fixed, Jump, Move, Throttle.
    private static byte[] GameplayFramePayload()
    {
        var writer = new PostcardWriter(64);
        writer.WriteU32(300);
        writer.WriteBool(false);
        writer.WriteI32(0);
        writer.WriteBool(false);
        writer.WriteBool(true);
        writer.WriteI32(2);
        writer.WriteBool(true);
        writer.WriteF32(1f);
        writer.WriteF32(-0.5f);
        writer.WriteF32(0.25f);
        return writer.ToArray();
    }

    /// Runs the input and networking generators together, as a build does:
    /// neither sees what the other generates.
    private static Compilation RunInputAndNetworkingGenerators(
        string source,
        string asset,
        out ImmutableArray<Diagnostic> generatorDiagnostics
    )
    {
        CSharpCompilation compilation = CSharpCompilation.Create(
            "InputFrameRpcTest",
            new[] { CSharpSyntaxTree.ParseText(source) },
            PlatformReferences(),
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary, allowUnsafe: true)
        );
        var options = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase)
        {
            ["build_property.RootNamespace"] = "Demo",
        };
        GeneratorDriver driver = CSharpGeneratorDriver.Create(
            new[] { new InputActionsGenerator().AsSourceGenerator(), new NetworkingGenerator().AsSourceGenerator() },
            additionalTexts: ImmutableArray.Create<AdditionalText>(
                new InMemoryAdditionalText("/project/Assets/Input/PlayerControls.acaciadata", asset)
            ),
            optionsProvider: new TestAnalyzerConfigOptionsProvider(options)
        );
        driver.RunGeneratorsAndUpdateCompilation(compilation, out Compilation output, out generatorDiagnostics);
        return output;
    }

    /// The signature the generated registration gives the frame RPC.
    private static ulong RpcSignature(Compilation output)
    {
        string registration = Assert
            .Single(output.SyntaxTrees, tree =>
                tree.FilePath.EndsWith("NetworkRegistration.g.cs", StringComparison.Ordinal)
            )
            .ToString();
        string prefix = $"new(0x{XxHash3.HashUtf8(FrameRpcPath):X16}UL, 0x";
        int start = registration.IndexOf(prefix, StringComparison.Ordinal);
        Assert.True(start >= 0, registration);
        return ulong.Parse(
            registration.AsSpan(start + prefix.Length, 16),
            NumberStyles.HexNumber,
            CultureInfo.InvariantCulture
        );
    }
}
