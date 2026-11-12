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
/// editor window state codec (<c>testdata/serialization/window_state/</c>) and
/// the input frame RPC codec (<c>testdata/serialization/input/</c>). Both
/// fixtures are authored here; regenerate with
/// <c>ACACIA_UPDATE_SERIALIZATION_FIXTURES=1</c>.
/// </summary>
public partial class SourceGeneratorTests
{
    private const BindingFlags AnyStatic = BindingFlags.Public | BindingFlags.NonPublic | BindingFlags.Static;

    // What InspectorPins.Describe prints for a window restored from the fixture.
    private const string RestoredInspector =
        "-12|Inspécteur 世|Assets|7|0f1e2d3c-4b5a-6978-8796-a5b4c3d2e1f0|3,1,2|b,a|" +
        "ignore-case|Name=120,Type=80|Scene,Assets|4,2.5|root:0.5,-1.25|transient=0";

    [Fact]
    public void SerializationGolden_WindowStateEncodesToItsFixture()
    {
        EditorFixture fixture = RunEditorGenerator(SnapshotWindowSource);
        Assert.Empty(fixture.Errors);

        fixture.Run(declared =>
        {
            Type codec = declared.Fixture.GetType("Acacia.Generated.WindowCodec_0", throwOnError: true)!;
            Type inspector = declared.Fixture.GetType("SnapshotEditor.Inspector", throwOnError: true)!;
            Type pins = declared.Fixture.GetType("SnapshotEditor.InspectorPins", throwOnError: true)!;

            object filled = Activator.CreateInstance(inspector)!;
            pins.GetMethod("Fill", AnyStatic)!.Invoke(null, new[] { filled });
            byte[] saved = (byte[])codec.GetMethod("Save", AnyStatic)!.Invoke(null, new[] { filled })!;

            byte[] bytes = SerializationFixtures.AssertBytes("window_state/inspector.bin", saved);

            // An i32 field count leads; the [NonSerialized] field is not counted.
            Assert.Equal(11, BitConverter.ToInt32(bytes, 0));
            Assert.Equal(
                RestoredInspector.Replace("transient=0", "transient=99", StringComparison.Ordinal),
                (string)pins.GetMethod("Describe", AnyStatic)!.Invoke(null, new[] { filled })!);
        });
    }

    [Fact]
    public void SerializationGolden_WindowStateFixtureDecodesIntoAFreshWindow()
    {
        EditorFixture fixture = RunEditorGenerator(SnapshotWindowSource);
        Assert.Empty(fixture.Errors);

        fixture.Run(declared =>
        {
            Type codec = declared.Fixture.GetType("Acacia.Generated.WindowCodec_0", throwOnError: true)!;
            Type inspector = declared.Fixture.GetType("SnapshotEditor.Inspector", throwOnError: true)!;
            Type pins = declared.Fixture.GetType("SnapshotEditor.InspectorPins", throwOnError: true)!;

            object loaded = Activator.CreateInstance(inspector)!;
            codec.GetMethod("Load", AnyStatic)!.Invoke(
                null, new[] { loaded, SerializationFixtures.Read("window_state/inspector.bin") });

            Assert.Equal(RestoredInspector, (string)pins.GetMethod("Describe", AnyStatic)!.Invoke(null, new[] { loaded })!);
        });
    }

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
