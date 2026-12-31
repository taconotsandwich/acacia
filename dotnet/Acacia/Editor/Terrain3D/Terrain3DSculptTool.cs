#nullable enable
using System.Numerics;
using Acacia.Editor.Authoring;
using Acacia.Editor.Inspection;
using Acacia.Editor.Undo;
using Acacia.Editor.World;
using Acacia.Engine;
using Acacia.Engine.Mathematics;

namespace Acacia.Editor.Terrain3D;

[EditorTool(
    "acacia.terrain3d.sculpt",
    Name = "Sculpt Terrain",
    ComponentTarget = typeof(Acacia.Engine.Terrain3D.Terrain3D),
    Icon = "builtin:terrain-sculpt",
    Dimensions = EditorTargetDimensions.D3
)]
internal sealed class Terrain3DSculptTool : EditorTool
{
    private const int PreviewSegments = 32;
    private const float MinStampSpacing = 0.25f;

    private readonly record struct TerrainHit(Vector3 Position, Vector3 Normal, float Distance, float Height);

    private NodeRef? _node;
    private TerrainHit? _hoverHit;
    private OperationScope? _scope;
    private Vector3? _lastStampPosition;

    internal static Terrain3DSculptBrush Brush => Terrain3DSculptBrush.Current;

    internal bool IsStroking => _scope is not null;

    public override bool IsAvailable() =>
        Selection.Nodes.Count == 1
        && Selection.Active is { } target
        && Inspector.GetComponentSchemas(target).Any(schema => schema.ComponentType == ComponentTypes.Terrain3D)
        && !Inspector.GetValue(target, ComponentTypes.Terrain3D, new PropertyPath("TerrainData")).AssetValue.IsEmpty;

    protected override void OnActivated()
    {
        _node = Selection.Active;
        _hoverHit = null;
        _lastStampPosition = null;
        EditorEvents.SelectionChanged += OnSelectionChanged;
        EditorEvents.WorldChanged += OnWorldChanged;
        EditorEvents.UndoChanged += OnUndoChanged;
    }

    protected override void OnWillBeDeactivated()
    {
        CancelStroke();
        EditorEvents.SelectionChanged -= OnSelectionChanged;
        EditorEvents.WorldChanged -= OnWorldChanged;
        EditorEvents.UndoChanged -= OnUndoChanged;
        _hoverHit = null;
        _node = null;
    }

    protected override void OnDisable()
    {
        CancelStroke();
        _hoverHit = null;
        _node = null;
    }

    protected override ToolResponse OnPointer(in ToolPointerEvent e)
    {
        if (Application.IsPlaying)
        {
            CancelStroke();
            return ToolResponse.Ignored;
        }

        if (_node is not { } target || target.IsEmpty)
        {
            return ToolResponse.Ignored;
        }

        _hoverHit = TryQueryTerrain(target, e.Ray);

        if (e.Phase == ToolPointerPhase.Move)
        {
            return _hoverHit is not null ? ToolResponse.Handled : ToolResponse.Ignored;
        }

        if (e.Phase == ToolPointerPhase.Down)
        {
            if (e.Button != ToolPointerButton.Primary || _hoverHit is not { } hit)
            {
                return ToolResponse.Ignored;
            }

            CancelStroke();
            _scope = EditorUndo.BeginOperationScope("Sculpt Terrain");
            _lastStampPosition = null;
            if (!TryApplyStamp(target, hit.Position))
            {
                CancelStroke();
                return ToolResponse.Handled;
            }

            _lastStampPosition = hit.Position;
            return ToolResponse.Captured;
        }

        if (_scope is null)
        {
            return ToolResponse.Ignored;
        }

        if (e.Phase == ToolPointerPhase.Drag && _hoverHit is { } dragHit)
        {
            float spacing = MathF.Max(MinStampSpacing, Brush.Radius * Brush.SpacingFactor);
            if (_lastStampPosition is not { } previous || Vector3.Distance(dragHit.Position, previous) >= spacing)
            {
                if (TryApplyStamp(target, dragHit.Position))
                {
                    _lastStampPosition = dragHit.Position;
                }
            }
        }

        if (e.Phase == ToolPointerPhase.Up)
        {
            CommitStroke();
        }

        return ToolResponse.Handled;
    }

    protected override ToolResponse OnKey(in ToolKeyEvent e)
    {
        if (!e.Pressed)
        {
            return ToolResponse.Ignored;
        }

        if (e.Key == Acacia.Engine.Input.Key.Escape && _scope is not null)
        {
            CancelStroke();
            return ToolResponse.Handled;
        }

        return ToolResponse.Ignored;
    }

    protected override void OnDraw(ToolDrawContext draw)
    {
        if (_hoverHit is not { } hit)
        {
            return;
        }

        var normal = hit.Normal.LengthSquared() > 1e-6f ? Vector3.Normalize(hit.Normal) : Vector3.UnitY;
        var reference = MathF.Abs(Vector3.Dot(normal, Vector3.UnitY)) < 0.99f ? Vector3.UnitY : Vector3.UnitX;
        var tangent = Vector3.Normalize(Vector3.Cross(reference, normal));
        var bitangent = Vector3.Cross(normal, tangent);

        float radius = Brush.Radius;
        var center = hit.Position + normal * 0.02f;
        var ringColor = Brush.Mode switch
        {
            Terrain3DSculptMode.Hole when !Brush.ClearHole => new Color(0xff / 255f, 0x63 / 255f, 0x69 / 255f, 0.85f),
            _ => new Color(0x6e / 255f, 0x94 / 255f, 0xcc / 255f, 0.85f),
        };

        Vector3 PointAt(int step)
        {
            float angle = step * (MathF.Tau / PreviewSegments);
            return center + (tangent * MathF.Cos(angle) + bitangent * MathF.Sin(angle)) * radius;
        }

        var previous = PointAt(0);
        for (int step = 1; step <= PreviewSegments; step++)
        {
            var next = PointAt(step);
            draw.Line(previous, next, ringColor, overlay: true);
            previous = next;
        }

        float tickLength = MathF.Min(radius * 0.4f, 1.5f);
        draw.Line(center, center + normal * tickLength, ringColor, overlay: true);
    }

    private void OnSelectionChanged(SelectionChangedEvent _)
    {
        CancelStroke();
        _node = Selection.Active;
        _hoverHit = null;
    }

    private void OnWorldChanged(WorldChangedEvent _)
    {
        CancelStroke();
        _node = Selection.Active;
        _hoverHit = null;
    }

    private void OnUndoChanged(UndoChangedEvent _)
    {
        if (_scope is null)
        {
            _hoverHit = null;
        }
    }

    private void CommitStroke()
    {
        var scope = _scope;
        _scope = null;
        _lastStampPosition = null;
        scope?.Dispose();
    }

    private void CancelStroke()
    {
        var scope = _scope;
        _scope = null;
        _lastStampPosition = null;
        if (scope is not null)
        {
            EditorUndo.AbortOperationScope(scope);
        }
    }

    private static TerrainHit? TryQueryTerrain(NodeRef target, Ray ray)
    {
        if (
            !float.IsFinite(ray.Origin.X)
            || !float.IsFinite(ray.Origin.Y)
            || !float.IsFinite(ray.Origin.Z)
            || !float.IsFinite(ray.Direction.X)
            || !float.IsFinite(ray.Direction.Y)
            || !float.IsFinite(ray.Direction.Z)
            || ray.Direction.LengthSquared() <= 1e-12f
        )
        {
            return null;
        }

        try
        {
            var wire = EditorApi.Invoke<EditorHostWireValue>(
                RouteIds.EDITOR_SESSION_TERRAIN3D_QUERY,
                EditorApi.Arg("node", target),
                EditorApi.Arg("origin", ray.Origin),
                EditorApi.Arg("direction", ray.Direction)
            );
            var fields = wire.AsObject();
            if (!fields.TryGetValue("hit", out var hitFlag) || !hitFlag.AsBool())
            {
                return null;
            }

            var position = ReadVector3(fields["position"]);
            var normal = ReadVector3(fields["normal"]);
            float distance = (float)fields["distance"].AsF64();
            float height = (float)fields["height"].AsF64();
            return new TerrainHit(position, normal, distance, height);
        }
        catch (EditorHostException)
        {
            return null;
        }
    }

    private static Vector3 ReadVector3(EditorHostWireValue value)
    {
        var list = value.AsList();
        return new Vector3((float)list[0].AsF64(), (float)list[1].AsF64(), (float)list[2].AsF64());
    }

    private static bool TryApplyStamp(NodeRef target, Vector3 position)
    {
        try
        {
            switch (Brush.Mode)
            {
                case Terrain3DSculptMode.Raise:
                    Terrain3DEditor.AddHeight(target, position, Brush.HeightDelta, Brush.Radius, Brush.Falloff);
                    break;
                case Terrain3DSculptMode.Lower:
                    Terrain3DEditor.AddHeight(target, position, -Brush.HeightDelta, Brush.Radius, Brush.Falloff);
                    break;
                case Terrain3DSculptMode.Smooth:
                    Terrain3DEditor.Smooth(target, position, Brush.Radius, Brush.Strength, Brush.Falloff);
                    break;
                case Terrain3DSculptMode.Flatten:
                    Terrain3DEditor.Flatten(
                        target,
                        position,
                        Brush.TargetHeight,
                        Brush.Radius,
                        Brush.Strength,
                        Brush.Falloff
                    );
                    break;
                case Terrain3DSculptMode.Paint:
                    Terrain3DEditor.Paint(
                        target,
                        position,
                        Brush.LayerIndex,
                        Brush.Radius,
                        Brush.Strength,
                        Brush.Falloff
                    );
                    break;
                case Terrain3DSculptMode.Hole:
                    Terrain3DEditor.SetHole(target, position, Brush.Radius, !Brush.ClearHole);
                    break;
            }

            return true;
        }
        catch (EditorHostException ex)
        {
            EditorReports.Warn(ex.Message);
            return false;
        }
        catch (InvalidOperationException ex)
        {
            EditorReports.Warn(ex.Message);
            return false;
        }
    }
}
