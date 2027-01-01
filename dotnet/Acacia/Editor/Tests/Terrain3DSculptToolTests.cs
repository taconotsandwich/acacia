#nullable enable
using System.Numerics;
using System.Reflection;
using System.Text.Json;
using Acacia.Editor.Authoring;
using Acacia.Editor.Inspection;
using Acacia.Editor.Terrain3D;
using Acacia.Engine;
using Acacia.Engine.CompilerServices;
using Acacia.Engine.Input;
using Acacia.Engine.Mathematics;
using Acacia.Engine.UI;
using Xunit;

namespace Acacia.Editor.Tests;

[Collection("AcaciaTerrain3DEditorPlayState")]
public sealed class Terrain3DSculptToolTests : IDisposable
{
    public Terrain3DSculptToolTests() => PlayModeRuntime.ResetManagedPlayForTests();

    public void Dispose() => PlayModeRuntime.ResetManagedPlayForTests();

    [Fact]
    public void ToolAttributeUsesDistinctTerrainSculptIconAndRemainsInternal()
    {
        var toolType = typeof(Terrain3DSculptTool);
        Assert.False(toolType.IsPublic);
        Assert.False(typeof(Terrain3DSculptBrush).IsPublic);
        Assert.False(typeof(Terrain3DSculptMode).IsPublic);

        var attr = Assert.Single(toolType.GetCustomAttributes<EditorToolAttribute>(inherit: false));
        Assert.Equal("acacia.terrain3d.sculpt", attr.Id);
        Assert.Equal("Sculpt Terrain", attr.DisplayName);
        Assert.Equal("builtin:terrain-sculpt", attr.Icon);
        Assert.NotEqual("builtin:tilemap-paint", attr.Icon);
        Assert.Equal(EditorTargetDimensions.D3, attr.Dimensions);
        Assert.Equal(typeof(Acacia.Engine.Terrain3D.Terrain3D), attr.ComponentTarget);
    }

    [Fact]
    public void PointerStrokeOpensOneScopeAppliesBrushAtSpacingAndCommitsOnPointerUp()
    {
        using var fixture = new Fixture();
        fixture.Activate();
        Terrain3DSculptBrush.Current.Radius = 4.0f;
        Terrain3DSculptBrush.Current.SpacingFactor = 0.5f;
        Terrain3DSculptBrush.Current.HeightDelta = 2.0f;

        Assert.Equal(
            ToolResponse.Captured,
            fixture.Tool.Pointer(Pointer(ToolPointerPhase.Down, ToolPointerButton.Primary, 10f, 10f))
        );
        Assert.True(fixture.Tool.IsStroking);
        Assert.Equal(1, fixture.BeginScopeCalls);
        Assert.Equal(1, fixture.BrushCalls);

        // Dragging less than spacing (4 * 0.5 = 2.0m) does not stamp again.
        fixture.Tool.Pointer(Pointer(ToolPointerPhase.Drag, ToolPointerButton.Primary, 10.5f, 10f));
        Assert.Equal(1, fixture.BrushCalls);

        // Dragging past spacing applies a second stamp inside the same scope.
        fixture.Tool.Pointer(Pointer(ToolPointerPhase.Drag, ToolPointerButton.Primary, 13.0f, 10f));
        Assert.Equal(2, fixture.BrushCalls);
        Assert.Equal(1, fixture.BeginScopeCalls);

        fixture.Tool.Pointer(Pointer(ToolPointerPhase.Up, ToolPointerButton.Primary, 13.0f, 10f));
        Assert.False(fixture.Tool.IsStroking);
        Assert.Equal(1, fixture.EndScopeCalls);
        Assert.Equal(0, fixture.AbortScopeCalls);
    }

    [Fact]
    public void EscapeAbortsActiveStrokeViaAbortOperationScopeRoute()
    {
        using var fixture = new Fixture();
        fixture.Activate();

        Assert.Equal(
            ToolResponse.Captured,
            fixture.Tool.Pointer(Pointer(ToolPointerPhase.Down, ToolPointerButton.Primary, 12f, 12f))
        );
        Assert.True(fixture.Tool.IsStroking);
        Assert.Equal(1, fixture.BeginScopeCalls);
        Assert.Equal(1, fixture.BrushCalls);

        Assert.Equal(
            ToolResponse.Handled,
            fixture.Tool.Key(new ToolKeyEvent(Key.Escape, Pressed: true, UIActionModifiers.None))
        );
        Assert.False(fixture.Tool.IsStroking);
        Assert.Equal(1, fixture.AbortScopeCalls);
        Assert.Equal(0, fixture.EndScopeCalls);
    }

    [Fact]
    public void PlayModeRefusesStrokesWithoutBridgeWrites()
    {
        using var fixture = new Fixture();
        fixture.Activate();
        ManagedServiceStartGate.BeginGeneration(() => true, static () => { });
        try
        {
            Assert.True(Application.IsPlaying);
            Assert.Equal(
                ToolResponse.Ignored,
                fixture.Tool.Pointer(Pointer(ToolPointerPhase.Down, ToolPointerButton.Primary, 10f, 10f))
            );
            Assert.False(fixture.Tool.IsStroking);
            Assert.Equal(0, fixture.QueryCalls);
            Assert.Equal(0, fixture.BeginScopeCalls);
            Assert.Equal(0, fixture.BrushCalls);
        }
        finally
        {
            ManagedServiceStartGate.BlockAndWait();
        }
    }

    [Fact]
    public void HoverMoveQueriesTerrainAndOnDrawEmitsBrushPreviewRingAtHitPoint()
    {
        using var fixture = new Fixture();
        fixture.Activate();
        Terrain3DSculptBrush.Current.Radius = 3.0f;

        Assert.Equal(
            ToolResponse.Handled,
            fixture.Tool.Pointer(Pointer(ToolPointerPhase.Move, ToolPointerButton.None, 20f, 15f))
        );
        Assert.Equal(1, fixture.QueryCalls);

        var draw = new ToolDrawContext(Matrix4x4.Identity, new Vector2(256, 256));
        fixture.Tool.Draw(draw);
        using var document = JsonDocument.Parse(draw.ToBytes());
        var lines = document
            .RootElement.GetProperty("shapes")
            .EnumerateArray()
            .Where(shape => shape.GetProperty("kind").GetString() == "line")
            .ToArray();
        // 32 ring segments + 1 normal tick.
        Assert.Equal(33, lines.Length);

        var firstFrom = ReadVec3(lines[0].GetProperty("from"));
        Assert.InRange(MathF.Abs(Vector2.Distance(new(firstFrom.X, firstFrom.Z), new(20f, 15f)) - 3.0f), 0f, 0.05f);
        Assert.InRange(firstFrom.Y, 4.9f, 5.1f);
    }

    private static Vector3 ReadVec3(JsonElement element) =>
        new(element[0].GetSingle(), element[1].GetSingle(), element[2].GetSingle());

    private static ToolPointerEvent Pointer(ToolPointerPhase phase, ToolPointerButton button, float x, float z) =>
        new(
            phase,
            button,
            UIActionModifiers.None,
            Vector2.Zero,
            new Ray(new Vector3(x, 25f, z), -Vector3.UnitY),
            Matrix4x4.Identity,
            new Vector2(256, 256)
        );

    private sealed class Fixture : IEditorHostTransport, IDisposable
    {
        private readonly IDisposable _scope;
        internal readonly Terrain3DSculptTool Tool = new();
        internal int QueryCalls;
        internal int BrushCalls;
        internal int BeginScopeCalls;
        internal int EndScopeCalls;
        internal int AbortScopeCalls;
        private ulong _nextScopeId = 1;

        internal Fixture()
        {
            Terrain3DSculptBrush.Current.Reset();
            _scope = EditorApi.InstallNativeHost(this);
            Tool.Enable();
        }

        internal void Activate() => Tool.Activated();

        public string Dispatch(string requestJson)
        {
            using var request = JsonDocument.Parse(requestJson);
            var root = request.RootElement;
            string api = root.GetProperty("api").GetString()!;
            var args = root.GetProperty("arguments");
            switch (api)
            {
                case RouteIds.EDITOR_SESSION_SELECTION_NODES:
                    return Success(new[] { "terrain-node" });
                case RouteIds.EDITOR_SESSION_SELECTION_ACTIVE:
                    return Success("terrain-node");
                case RouteIds.EDITOR_SESSION_INSPECTOR_GET_COMPONENT_SCHEMAS:
                    return Success(
                        new[]
                        {
                            new
                            {
                                componentType = ComponentTypes.Terrain3DKey,
                                displayName = "Terrain 3D",
                                source = nameof(InspectorSchemaSource.Generated),
                                allowMultiple = false,
                                properties = Array.Empty<object>(),
                            },
                        }
                    );
                case RouteIds.EDITOR_SESSION_INSPECTOR_GET_VALUE:
                    return Success(
                        new
                        {
                            kind = nameof(PropertyValueWireKind.Value),
                            value = new { asset = "00000000-0000-0000-0000-000000000001" },
                        }
                    );
                case RouteIds.EDITOR_SESSION_TERRAIN3D_QUERY:
                {
                    QueryCalls++;
                    var origin = args.GetProperty("origin");
                    float x = origin[0].GetSingle();
                    float z = origin[2].GetSingle();
                    return Success(
                        new
                        {
                            hit = true,
                            position = new[] { x, 5.0f, z },
                            normal = new[] { 0.0f, 1.0f, 0.0f },
                            distance = 20.0f,
                            height = 5.0f,
                        }
                    );
                }
                case RouteIds.EDITOR_SESSION_TERRAIN3D_APPLY_BRUSH:
                    BrushCalls++;
                    return Success(null);
                case RouteIds.EDITOR_SESSION_UNDO_BEGIN_OPERATION_SCOPE:
                    BeginScopeCalls++;
                    return Success(_nextScopeId++);
                case RouteIds.EDITOR_SESSION_UNDO_END_OPERATION_SCOPE:
                    EndScopeCalls++;
                    return Success(null);
                case RouteIds.EDITOR_SESSION_UNDO_ABORT_OPERATION_SCOPE:
                    AbortScopeCalls++;
                    return Success(null);
                default:
                    throw new InvalidOperationException($"Unexpected test route: {api}");
            }
        }

        private static string Success(object? value) =>
            JsonSerializer.Serialize(
                new
                {
                    value,
                    error = (object?)null,
                    message = "",
                    refreshHints = Array.Empty<string>(),
                }
            );

        public void Dispose()
        {
            Tool.WillBeDeactivated();
            Tool.Disable();
            _scope.Dispose();
            Terrain3DSculptBrush.Current.Reset();
        }
    }
}
