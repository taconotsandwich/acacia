#nullable enable
using System.Numerics;
using System.Text.Json;
using Acacia.Editor.Terrain3D;
using Acacia.Editor.World;
using Acacia.Engine;
using Acacia.Engine.CompilerServices;
using Xunit;
using Terrain3DComponent = Acacia.Engine.Terrain3D.Terrain3D;

namespace Acacia.Editor.Tests;

[Collection("AcaciaTerrain3DEditorPlayState")]
public sealed class Terrain3DEditorTests : IDisposable
{
    private static readonly NodeRef TerrainNode = new("terrain-node-1");

    public Terrain3DEditorTests() => PlayModeRuntime.ResetManagedPlayForTests();

    public void Dispose() => PlayModeRuntime.ResetManagedPlayForTests();

    [Fact]
    public void AllMethods_ThrowEditorBridgeUnavailableWithoutBridge()
    {
        Assert.Throws<EditorBridgeUnavailableException>(() =>
            Terrain3DEditor.SetHeight(TerrainNode, Vector3.Zero, 1.0f)
        );
        Assert.Throws<EditorBridgeUnavailableException>(() =>
            Terrain3DEditor.AddHeight(TerrainNode, Vector3.Zero, 1.0f, 2.0f)
        );
        Assert.Throws<EditorBridgeUnavailableException>(() =>
            Terrain3DEditor.Smooth(TerrainNode, Vector3.Zero, 2.0f, 0.5f)
        );
        Assert.Throws<EditorBridgeUnavailableException>(() =>
            Terrain3DEditor.Flatten(TerrainNode, Vector3.Zero, 3.0f, 2.0f, 0.5f)
        );
        Assert.Throws<EditorBridgeUnavailableException>(() =>
            Terrain3DEditor.Paint(TerrainNode, Vector3.Zero, 0, 2.0f, 0.5f)
        );
        Assert.Throws<EditorBridgeUnavailableException>(() =>
            Terrain3DEditor.SetHole(TerrainNode, Vector3.Zero, 2.0f, true)
        );
    }

    [Fact]
    public void Validation_RejectsInvalidArgumentsBeforeDispatch()
    {
        var bridge = new RecordingBridge();
        using var scope = EditorApi.InstallBridge(bridge);

        Assert.Throws<ArgumentException>(() => Terrain3DEditor.SetHeight(default, Vector3.Zero, 1.0f));
        Assert.Throws<ArgumentException>(() =>
            Terrain3DEditor.SetHeight(TerrainNode, new Vector3(float.NaN, 0.0f, 0.0f), 1.0f)
        );
        Assert.Throws<ArgumentException>(() => Terrain3DEditor.SetHeight(TerrainNode, Vector3.Zero, float.NaN));
        Assert.Throws<ArgumentException>(() => Terrain3DEditor.AddHeight(TerrainNode, Vector3.Zero, float.NaN, 1.0f));
        Assert.Throws<ArgumentException>(() => Terrain3DEditor.Smooth(TerrainNode, Vector3.Zero, 0.0f, 0.5f));
        Assert.Throws<ArgumentException>(() => Terrain3DEditor.Smooth(TerrainNode, Vector3.Zero, 1.0f, 1.5f));
        Assert.Throws<ArgumentException>(() =>
            Terrain3DEditor.Smooth(TerrainNode, Vector3.Zero, 1.0f, 0.5f, (Terrain3DFalloff)3)
        );
        Assert.Throws<ArgumentException>(() =>
            Terrain3DEditor.Flatten(TerrainNode, Vector3.Zero, float.PositiveInfinity, 1.0f, 0.5f)
        );
        Assert.Throws<ArgumentException>(() =>
            Terrain3DEditor.Flatten(TerrainNode, Vector3.Zero, 5.0f, 1.0f, 0.5f, (Terrain3DFalloff)3)
        );
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            Terrain3DEditor.Paint(TerrainNode, Vector3.Zero, -1, 1.0f, 0.5f)
        );
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            Terrain3DEditor.Paint(TerrainNode, Vector3.Zero, Terrain3DComponent.MaxLayers, 1.0f, 0.5f)
        );
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            Terrain3DEditor.Paint(TerrainNode, Vector3.Zero, Terrain3DComponent.MaxLayers + 1, 1.0f, 0.5f)
        );
        Assert.Throws<ArgumentException>(() =>
            Terrain3DEditor.Paint(TerrainNode, Vector3.Zero, 0, 1.0f, 0.5f, (Terrain3DFalloff)(-1))
        );
        Assert.Throws<ArgumentException>(() => Terrain3DEditor.SetHole(TerrainNode, Vector3.Zero, -1.0f, true));

        Assert.Empty(bridge.Calls);
    }

    [Fact]
    public void AllSixMethods_DispatchApplyBrushRouteWithExpectedArguments()
    {
        var bridge = new RecordingBridge();
        using var scope = EditorApi.InstallBridge(bridge);
        var pos = new Vector3(12.5f, 3.0f, 45.25f);

        Terrain3DEditor.SetHeight(TerrainNode, pos, 18.0f);
        Terrain3DEditor.AddHeight(TerrainNode, pos, -4.5f, 6.0f, Terrain3DFalloff.Linear);
        Terrain3DEditor.Smooth(TerrainNode, pos, 5.0f, 0.75f);
        Terrain3DEditor.Flatten(TerrainNode, pos, 10.0f, 8.0f, 0.5f);
        Terrain3DEditor.Paint(
            TerrainNode,
            pos,
            Terrain3DComponent.MaxLayers - 1,
            4.0f,
            0.8f,
            Terrain3DFalloff.Constant
        );
        Terrain3DEditor.SetHole(TerrainNode, pos, 3.0f, true);

        Assert.Equal(6, bridge.Calls.Count);
        foreach (var call in bridge.Calls)
        {
            Assert.Equal(RouteIds.EDITOR_SESSION_TERRAIN3D_APPLY_BRUSH, call.Api);
            Assert.Equal(TerrainNode, call.Arguments["node"]);
            Assert.Equal(pos, call.Arguments["position"]);
        }

        Assert.Equal("setHeight", bridge.Calls[0].Arguments["operation"]);
        Assert.Equal(1.0f, bridge.Calls[0].Arguments["radius"]);
        Assert.Equal(18.0f, bridge.Calls[0].Arguments["height"]);

        Assert.Equal("addHeight", bridge.Calls[1].Arguments["operation"]);
        Assert.Equal(6.0f, bridge.Calls[1].Arguments["radius"]);
        Assert.Equal(-4.5f, bridge.Calls[1].Arguments["delta"]);
        Assert.Equal(1.0f, bridge.Calls[1].Arguments["falloff"]);

        Assert.Equal("smooth", bridge.Calls[2].Arguments["operation"]);
        Assert.Equal(5.0f, bridge.Calls[2].Arguments["radius"]);
        Assert.Equal(0.75f, bridge.Calls[2].Arguments["strength"]);
        Assert.Equal(2.0f, bridge.Calls[2].Arguments["falloff"]);

        Assert.Equal("flatten", bridge.Calls[3].Arguments["operation"]);
        Assert.Equal(8.0f, bridge.Calls[3].Arguments["radius"]);
        Assert.Equal(10.0f, bridge.Calls[3].Arguments["targetHeight"]);
        Assert.Equal(0.5f, bridge.Calls[3].Arguments["strength"]);
        Assert.Equal(2.0f, bridge.Calls[3].Arguments["falloff"]);

        Assert.Equal("paint", bridge.Calls[4].Arguments["operation"]);
        Assert.Equal(4.0f, bridge.Calls[4].Arguments["radius"]);
        Assert.Equal(Terrain3DComponent.MaxLayers - 1, bridge.Calls[4].Arguments["layerIndex"]);
        Assert.Equal(0.8f, bridge.Calls[4].Arguments["strength"]);
        Assert.Equal(0.0f, bridge.Calls[4].Arguments["falloff"]);

        Assert.Equal("setHole", bridge.Calls[5].Arguments["operation"]);
        Assert.Equal(3.0f, bridge.Calls[5].Arguments["radius"]);
        Assert.Equal(true, bridge.Calls[5].Arguments["isHole"]);
    }

    [Fact]
    public void ManagedPlayActive_RefusesAllMethodsWithCanonicalMessageAndRecoversAfterPlayEnds()
    {
        var bridge = new RecordingBridge();
        using var scope = EditorApi.InstallBridge(bridge);

        ManagedServiceStartGate.BeginGeneration(() => true, static () => { });
        try
        {
            Assert.True(Application.IsPlaying);
            var actions = new Action[]
            {
                () => Terrain3DEditor.SetHeight(TerrainNode, Vector3.Zero, 4.0f, 2.0f),
                () => Terrain3DEditor.AddHeight(TerrainNode, Vector3.Zero, 1.0f, 2.0f),
                () => Terrain3DEditor.Smooth(TerrainNode, Vector3.Zero, 2.0f, 0.5f),
                () => Terrain3DEditor.Flatten(TerrainNode, Vector3.Zero, 4.0f, 2.0f, 0.5f),
                () => Terrain3DEditor.Paint(TerrainNode, Vector3.Zero, 0, 2.0f, 0.5f),
                () => Terrain3DEditor.SetHole(TerrainNode, Vector3.Zero, 2.0f, true),
            };
            foreach (var action in actions)
            {
                var ex = Assert.Throws<InvalidOperationException>(action);
                Assert.Equal(Terrain3DEditor.PlayRefusalMessage, ex.Message);
            }

            Assert.Empty(bridge.Calls);
        }
        finally
        {
            ManagedServiceStartGate.BlockAndWait();
        }

        Assert.False(Application.IsPlaying);
        Terrain3DEditor.SetHeight(TerrainNode, Vector3.Zero, 4.0f, 2.0f);
        Assert.Single(bridge.Calls);
    }

#if !ACACIA_ENGINE_PACKAGE_FILTERED || (ACACIA_ENGINE_PACKAGE_ACACIA_UI && ACACIA_ENGINE_PACKAGE_ACACIA_RENDERING)
    [Fact]
    public void Brushes_ShareOneDefaultFalloff()
    {
        var bridge = new RecordingBridge();
        using var scope = EditorApi.InstallBridge(bridge);
        Terrain3DEditor.AddHeight(TerrainNode, Vector3.Zero, 1.0f, 2.0f);
        Terrain3DEditor.Smooth(TerrainNode, Vector3.Zero, 2.0f, 0.5f);
        Terrain3DEditor.Flatten(TerrainNode, Vector3.Zero, 4.0f, 2.0f, 0.5f);
        Terrain3DEditor.Paint(TerrainNode, Vector3.Zero, 0, 2.0f, 0.5f);
        Assert.All(bridge.Calls, call => Assert.Equal((float)Terrain3DFalloff.Smooth, call.Arguments["falloff"]));
        Assert.Equal(4, bridge.Calls.Count);
    }

    [Fact]
    public void NativeHostRoute_SerializesVector3AndMatchesPlayRefusalMessage()
    {
        var wireJson = NativeEditorHostWire.SerializeRequest(
            new EditorHostRequest(
                RouteIds.EDITOR_SESSION_TERRAIN3D_APPLY_BRUSH,
                new Dictionary<string, object?>(StringComparer.Ordinal)
                {
                    ["node"] = TerrainNode,
                    ["operation"] = "flatten",
                    ["position"] = new Vector3(1.5f, 2.5f, 3.5f),
                    ["radius"] = 4.0f,
                    ["targetHeight"] = 10.0f,
                    ["strength"] = 0.5f,
                    ["falloff"] = 1.0f,
                },
                ExpectedResultType: null
            )
        );
        using (var doc = JsonDocument.Parse(wireJson))
        {
            var position = doc
                .RootElement.GetProperty("arguments")
                .GetProperty("position")
                .EnumerateArray()
                .Select(item => item.GetDouble())
                .ToArray();
            Assert.Equal([1.5, 2.5, 3.5], position);
        }

        string library =
            OperatingSystem.IsWindows() ? "acacia_editor.dll"
            : OperatingSystem.IsMacOS() ? "libacacia_editor.dylib"
            : "libacacia_editor.so";
        using var registration = NativeEditorHostTransport.RegisterLibraryPathForTesting(
            Path.Combine(AppContext.BaseDirectory, library)
        );
        using var transport = new NativeEditorHostTransport();
        using var hostScope = EditorApi.InstallNativeHost(transport);

        // The bare native host has no open project, so reaching the registered
        // ApplyBrush handler succeeds through wire serialization and argument
        // parsing (never MissingRoute or InvalidArguments) and fails on project state.
        var noProjectEx = Assert.Throws<EditorHostException>(() =>
            Terrain3DEditor.SetHeight(TerrainNode, new Vector3(16.0f, 0.0f, 16.0f), 10.0f, 4.0f)
        );
        Assert.NotEqual(EditorHostErrorKind.MissingRoute, noProjectEx.Kind);
        Assert.NotEqual(EditorHostErrorKind.InvalidArguments, noProjectEx.Kind);

        // A native host Play refusal surfaces as InvalidOperationException (via
        // EditorHostException) with the exact same canonical message as C# Play refusal.
        var playRefusingTransport = new PlayRefusingTransport();
        using (EditorApi.InstallNativeHost(playRefusingTransport))
        {
            var facadeEx = Assert.Throws<EditorHostException>(() =>
                Terrain3DEditor.SetHeight(TerrainNode, new Vector3(16.0f, 0.0f, 16.0f), 10.0f, 4.0f)
            );
            Assert.IsAssignableFrom<InvalidOperationException>(facadeEx);
            Assert.Equal(EditorHostErrorKind.State, facadeEx.Kind);
            Assert.Equal(Terrain3DEditor.PlayRefusalMessage, facadeEx.Message);
        }
    }

    private sealed class PlayRefusingTransport : IEditorHostTransport
    {
        public string Dispatch(string requestJson) =>
            JsonSerializer.Serialize(
                new
                {
                    value = (object?)null,
                    error = new { kind = "State", message = Terrain3DEditor.PlayRefusalMessage },
                    message = "",
                    refreshHints = Array.Empty<string>(),
                }
            );
    }
#endif

    private sealed class RecordingBridge : IEditorBridge
    {
        internal List<(string Api, IReadOnlyDictionary<string, object?> Arguments)> Calls { get; } = [];

        public T Invoke<T>(string api, IReadOnlyDictionary<string, object?> arguments)
        {
            Calls.Add((api, arguments));
            return default!;
        }

        public void Invoke(string api, IReadOnlyDictionary<string, object?> arguments) => Calls.Add((api, arguments));
    }
}
