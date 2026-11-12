using System.Collections.Immutable;
using System.Numerics;
using System.Reflection;
using System.Runtime.Loader;
using Acacia.Engine.Networking;
using Acacia.SourceGenerator;
using Microsoft.CodeAnalysis;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// Golden bytes for the codecs a generator emits into the user assembly: the
/// input frame RPC codec (<c>testdata/serialization/input/</c>). The fixture
/// is authored here; regenerate with
/// <c>ACACIA_UPDATE_SERIALIZATION_FIXTURES=1</c>.
/// </summary>
public partial class SourceGeneratorTests
{
    /// <summary>
    /// The generated <c>GameplayFrame</c> RPC codec: tick, then the frame's
    /// members by name. The decode side goes through the generated server RPC
    /// dispatch, as a received frame does.
    /// </summary>
    [Fact]
    public void SerializationGolden_GameplayFrameRoundTripsThroughItsFixture()
    {
        Compilation output = RunInputAndNetworkingGenerators(
            FrameRpcScript, FixedStepAsset, out ImmutableArray<Diagnostic> diagnostics);
        Assert.DoesNotContain(diagnostics, d => d.Severity == DiagnosticSeverity.Error);

        var context = new AssemblyLoadContext(nameof(SerializationGolden_GameplayFrameRoundTripsThroughItsFixture), isCollectible: true);
        try
        {
            Assembly assembly = context.LoadFromStream(new MemoryStream(EmitImage(output)));
            Type frameType = assembly.GetType("Demo.PlayerControls+GameplayFrame", throwOnError: true)!;
            object frame = Activator.CreateInstance(
                frameType,
                300u,
                new InputButtonState(false, 0, false),
                new InputButtonState(true, 2, true),
                new Vector2(1f, -0.5f),
                0.25f)!;
            MethodInfo echo = assembly.GetType("Game.FrameEcho", throwOnError: true)!.GetMethod("Write")!;

            byte[] bytes = SerializationFixtures.AssertBytes(
                "input/gameplay_frame.bin", (byte[])echo.Invoke(null, new[] { frame })!);

            Type pilotType = assembly.GetType("Game.Pilot", throwOnError: true)!;
            var pilot = (IGeneratedScriptMethods)Activator.CreateInstance(pilotType)!;
            pilot.InvokeScriptMethod(XxHash3.HashUtf8(FrameRpcPath), NetworkingIntegrationTests.RpcArguments(bytes));
            Assert.Equal(frame, pilotType.GetProperty("Last")!.GetValue(pilot));
        }
        finally
        {
            context.Unload();
        }
    }
}
