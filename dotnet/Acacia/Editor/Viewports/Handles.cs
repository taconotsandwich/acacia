using System.Numerics;
using Acacia.Editor.Authoring;
using Acacia.Engine.Mathematics;

namespace Acacia.Editor.Viewports;

/// <summary>Lifecycle phase of an interactive editor handle manipulation.</summary>
public enum HandleChange
{
    None,
    Started,
    Changed,
    Ended,
}

/// <summary>Interaction state returned by <see cref="EditorHandles"/> methods.</summary>
public readonly record struct HandleInteraction(bool Active, bool Hot, HandleChange Change)
{
    public bool IsChanged => Change == HandleChange.Changed;
}

/// <summary>
/// Immediate-mode interactive viewport handle controller for custom <see cref="EditorTool"/> classes.
/// Pass <c>pointer</c> in OnPointer and <c>draw</c> in OnDraw (or both together).
/// </summary>
public sealed class EditorHandles
{
    // The editor theme's axis colors, and each moved 35% of the way toward
    // white in oklab, which a hovered axis takes.
    private static readonly Color[] AxisColors =
    {
        Srgb(0xff, 0x6b, 0x6b),
        Srgb(0x7b, 0xd8, 0x8f),
        Srgb(0x6c, 0xb6, 0xff),
    };

    private static readonly Color[] AxisHoverColors =
    {
        Srgb(0xff, 0xa3, 0x9e),
        Srgb(0xac, 0xe6, 0xb6),
        Srgb(0xa1, 0xd0, 0xff),
    };

    // The theme's accent, the accent moved 35% of the way toward white in
    // oklab, and the text color a dragged part takes.
    private static readonly Color AccentColor = Srgb(0x6e, 0x94, 0xcc);
    private static readonly Color AccentHoverColor = Srgb(0x9f, 0xb9, 0xdf);
    private static readonly Color ActiveColor = Srgb(0xec, 0xec, 0xf2);

    private ulong? hotId;
    private byte hotPart;
    private ulong? activeId;
    private byte activePart;
    private Vector3 dragOrigin;
    private Vector3 dragAxis;
    private Vector3 dragStartPoint;
    private float dragStartAngle;
    private Vector3 dragStartVec;
    private Quaternion dragStartRot;
    private float dragScaleRef;

    public HandleInteraction PositionHandle(
        ulong id,
        ref Vector3 position,
        Quaternion rotation,
        ToolPointerEvent? pointer = null,
        ToolDrawContext? draw = null)
    {
        var rot = NormalizeQuat(rotation);
        var axes = new[]
        {
            Vector3.Transform(Vector3.UnitX, rot),
            Vector3.Transform(Vector3.UnitY, rot),
            Vector3.Transform(Vector3.UnitZ, rot),
        };
        var change = HandleChange.None;

        if (pointer is { } ev)
        {
            var scale = DpScale(ev.ViewProjection, ev.ViewSize, position, 84f);
            switch (ev.Phase)
            {
                case ToolPointerPhase.Move:
                {
                    var hit = HitAxes(ev.Position, ev.ViewProjection, ev.ViewSize, position, axes, scale, 10f);
                    UpdateHot(id, hit);
                    break;
                }
                case ToolPointerPhase.Down when ev.Button == ToolPointerButton.Primary:
                {
                    var hit = HitAxes(ev.Position, ev.ViewProjection, ev.ViewSize, position, axes, scale, 10f);
                    if (hit != 0)
                    {
                        var axis = axes[hit - 1];
                        activeId = id;
                        activePart = hit;
                        hotId = id;
                        hotPart = hit;
                        dragOrigin = position;
                        dragAxis = axis;
                        dragStartPoint = ProjectRayOntoAxis(ev.Ray.Origin, ev.Ray.Direction, position, axis);
                        dragStartVec = position;
                        change = HandleChange.Started;
                    }
                    break;
                }
                case ToolPointerPhase.Drag when activeId == id:
                {
                    var cur = ProjectRayOntoAxis(ev.Ray.Origin, ev.Ray.Direction, dragOrigin, dragAxis);
                    var moved = Vector3.Dot(cur - dragStartPoint, dragAxis);
                    position = dragStartVec + dragAxis * moved;
                    change = HandleChange.Changed;
                    break;
                }
                case ToolPointerPhase.Up when activeId == id:
                    activeId = null;
                    activePart = 0;
                    change = HandleChange.Ended;
                    break;
            }
        }

        if (draw is not null)
        {
            var scale = DrawScale(draw, position, 84f);
            for (var i = 0; i < 3; i++)
            {
                var part = (byte)(i + 1);
                var active = activeId == id && activePart == part;
                var hot = hotId == id && hotPart == part;
                var color = PartColor(active, hot, AxisColors[i], AxisHoverColors[i]);
                var tip = position + axes[i] * scale;
                draw.Line(position, tip, color);
                draw.ScreenDisc(tip, 6f, color);
            }
        }

        return new HandleInteraction(activeId == id, hotId == id, change);
    }

    public HandleInteraction RotationHandle(
        ulong id,
        Vector3 position,
        ref Quaternion rotation,
        ToolPointerEvent? pointer = null,
        ToolDrawContext? draw = null)
    {
        var rot = NormalizeQuat(rotation);
        var axes = new[]
        {
            Vector3.Transform(Vector3.UnitX, rot),
            Vector3.Transform(Vector3.UnitY, rot),
            Vector3.Transform(Vector3.UnitZ, rot),
        };
        var change = HandleChange.None;

        if (pointer is { } ev)
        {
            var radius = DpScale(ev.ViewProjection, ev.ViewSize, position, 78f);
            switch (ev.Phase)
            {
                case ToolPointerPhase.Move:
                {
                    var hit = HitRings(ev.Position, ev.ViewProjection, ev.ViewSize, position, axes, radius, 10f);
                    UpdateHot(id, hit);
                    break;
                }
                case ToolPointerPhase.Down when ev.Button == ToolPointerButton.Primary:
                {
                    var hit = HitRings(ev.Position, ev.ViewProjection, ev.ViewSize, position, axes, radius, 10f);
                    if (hit != 0)
                    {
                        var axis = axes[hit - 1];
                        if (ProjectRayOntoPlane(ev.Ray.Origin, ev.Ray.Direction, position, axis) is { } pt)
                        {
                            activeId = id;
                            activePart = hit;
                            hotId = id;
                            hotPart = hit;
                            dragOrigin = position;
                            dragAxis = axis;
                            dragStartAngle = AngleInPlane(pt - position, axis);
                            dragStartRot = rot;
                            change = HandleChange.Started;
                        }
                    }
                    break;
                }
                case ToolPointerPhase.Drag when activeId == id:
                {
                    if (ProjectRayOntoPlane(ev.Ray.Origin, ev.Ray.Direction, dragOrigin, dragAxis) is { } pt)
                    {
                        var angle = AngleInPlane(pt - dragOrigin, dragAxis);
                        var delta = WrapAnglePi(angle - dragStartAngle);
                        rotation = Quaternion.Normalize(Quaternion.CreateFromAxisAngle(dragAxis, delta) * dragStartRot);
                        change = HandleChange.Changed;
                    }
                    break;
                }
                case ToolPointerPhase.Up when activeId == id:
                    activeId = null;
                    activePart = 0;
                    change = HandleChange.Ended;
                    break;
            }
        }

        if (draw is not null)
        {
            var radius = DrawScale(draw, position, 78f);
            for (var i = 0; i < 3; i++)
            {
                var part = (byte)(i + 1);
                var active = activeId == id && activePart == part;
                var hot = hotId == id && hotPart == part;
                var color = PartColor(active, hot, AxisColors[i], AxisHoverColors[i]);
                DrawDisc(draw, position, axes[i], radius, color);
            }
        }

        return new HandleInteraction(activeId == id, hotId == id, change);
    }

    public HandleInteraction ScaleHandle(
        ulong id,
        Vector3 position,
        Quaternion rotation,
        ref Vector3 scale,
        ToolPointerEvent? pointer = null,
        ToolDrawContext? draw = null)
    {
        var rot = NormalizeQuat(rotation);
        var axes = new[]
        {
            Vector3.Transform(Vector3.UnitX, rot),
            Vector3.Transform(Vector3.UnitY, rot),
            Vector3.Transform(Vector3.UnitZ, rot),
        };
        var change = HandleChange.None;

        if (pointer is { } ev)
        {
            var gizmoLen = DpScale(ev.ViewProjection, ev.ViewSize, position, 84f);
            switch (ev.Phase)
            {
                case ToolPointerPhase.Move:
                {
                    var hit = HitAxes(ev.Position, ev.ViewProjection, ev.ViewSize, position, axes, gizmoLen, 10f);
                    UpdateHot(id, hit);
                    break;
                }
                case ToolPointerPhase.Down when ev.Button == ToolPointerButton.Primary:
                {
                    var hit = HitAxes(ev.Position, ev.ViewProjection, ev.ViewSize, position, axes, gizmoLen, 10f);
                    if (hit != 0)
                    {
                        var axis = axes[hit - 1];
                        activeId = id;
                        activePart = hit;
                        hotId = id;
                        hotPart = hit;
                        dragOrigin = position;
                        dragAxis = axis;
                        dragStartPoint = ProjectRayOntoAxis(ev.Ray.Origin, ev.Ray.Direction, position, axis);
                        dragStartVec = scale;
                        dragScaleRef = MathF.Max(gizmoLen, 1e-3f);
                        change = HandleChange.Started;
                    }
                    break;
                }
                case ToolPointerPhase.Drag when activeId == id:
                {
                    var cur = ProjectRayOntoAxis(ev.Ray.Origin, ev.Ray.Direction, dragOrigin, dragAxis);
                    var moved = Vector3.Dot(cur - dragStartPoint, dragAxis);
                    var factor = MathF.Max(1f + moved / dragScaleRef, 0.01f);
                    scale = activePart switch
                    {
                        1 => new Vector3(dragStartVec.X * factor, dragStartVec.Y, dragStartVec.Z),
                        2 => new Vector3(dragStartVec.X, dragStartVec.Y * factor, dragStartVec.Z),
                        3 => new Vector3(dragStartVec.X, dragStartVec.Y, dragStartVec.Z * factor),
                        _ => scale,
                    };
                    change = HandleChange.Changed;
                    break;
                }
                case ToolPointerPhase.Up when activeId == id:
                    activeId = null;
                    activePart = 0;
                    change = HandleChange.Ended;
                    break;
            }
        }

        if (draw is not null)
        {
            var gizmoLen = DrawScale(draw, position, 84f);
            for (var i = 0; i < 3; i++)
            {
                var part = (byte)(i + 1);
                var active = activeId == id && activePart == part;
                var hot = hotId == id && hotPart == part;
                var color = PartColor(active, hot, AxisColors[i], AxisHoverColors[i]);
                var tip = position + axes[i] * gizmoLen;
                draw.Line(position, tip, color);
                draw.ScreenSquare(tip, 7f, color);
            }
        }

        return new HandleInteraction(activeId == id, hotId == id, change);
    }

    public HandleInteraction Slider(
        ulong id,
        ref Vector3 position,
        Vector3 direction,
        float sizePx = 10f,
        ToolPointerEvent? pointer = null,
        ToolDrawContext? draw = null)
    {
        var dir = direction.LengthSquared() > 1e-6f ? Vector3.Normalize(direction) : Vector3.UnitY;
        var change = HandleChange.None;

        if (pointer is { } ev)
        {
            var hit = HitPoint(ev.Position, ev.ViewProjection, ev.ViewSize, position, MathF.Max(sizePx, 10f));
            switch (ev.Phase)
            {
                case ToolPointerPhase.Move:
                    UpdateHot(id, hit ? (byte)1 : (byte)0);
                    break;
                case ToolPointerPhase.Down when ev.Button == ToolPointerButton.Primary && hit:
                    activeId = id;
                    hotId = id;
                    dragOrigin = position;
                    dragAxis = dir;
                    dragStartPoint = ProjectRayOntoAxis(ev.Ray.Origin, ev.Ray.Direction, position, dir);
                    dragStartVec = position;
                    change = HandleChange.Started;
                    break;
                case ToolPointerPhase.Drag when activeId == id:
                {
                    var cur = ProjectRayOntoAxis(ev.Ray.Origin, ev.Ray.Direction, dragOrigin, dragAxis);
                    var moved = Vector3.Dot(cur - dragStartPoint, dragAxis);
                    position = dragStartVec + dragAxis * moved;
                    change = HandleChange.Changed;
                    break;
                }
                case ToolPointerPhase.Up when activeId == id:
                    activeId = null;
                    change = HandleChange.Ended;
                    break;
            }
        }

        if (draw is not null)
        {
            var color = PartColor(activeId == id, hotId == id, AccentColor, AccentHoverColor);
            draw.ScreenDisc(position, MathF.Max(sizePx, 6f), color);
        }

        return new HandleInteraction(activeId == id, hotId == id, change);
    }

    public HandleInteraction RadiusHandle(
        ulong id,
        Vector3 center,
        Vector3 normal,
        ref float radius,
        ToolPointerEvent? pointer = null,
        ToolDrawContext? draw = null)
    {
        var n = normal.LengthSquared() > 1e-6f ? Vector3.Normalize(normal) : Vector3.UnitY;
        var (u, v) = OrthonormalPair(n);
        var grips = new[] { center + u * radius, center - u * radius, center + v * radius, center - v * radius };
        var change = HandleChange.None;

        if (pointer is { } ev)
        {
            var hit = grips.Any(g => HitPoint(ev.Position, ev.ViewProjection, ev.ViewSize, g, 10f));
            switch (ev.Phase)
            {
                case ToolPointerPhase.Move:
                    UpdateHot(id, hit ? (byte)1 : (byte)0);
                    break;
                case ToolPointerPhase.Down when ev.Button == ToolPointerButton.Primary && hit:
                    if (ProjectRayOntoPlane(ev.Ray.Origin, ev.Ray.Direction, center, n) is not null)
                    {
                        activeId = id;
                        hotId = id;
                        dragOrigin = center;
                        dragAxis = n;
                        change = HandleChange.Started;
                    }
                    break;
                case ToolPointerPhase.Drag when activeId == id:
                    if (ProjectRayOntoPlane(ev.Ray.Origin, ev.Ray.Direction, dragOrigin, dragAxis) is { } pt)
                    {
                        radius = MathF.Max(Vector3.Distance(pt, dragOrigin), 0.01f);
                        change = HandleChange.Changed;
                    }
                    break;
                case ToolPointerPhase.Up when activeId == id:
                    activeId = null;
                    change = HandleChange.Ended;
                    break;
            }
        }

        if (draw is not null)
        {
            var color = PartColor(activeId == id, hotId == id, AccentColor, AccentHoverColor);
            DrawDisc(draw, center, n, radius, color);
            foreach (var grip in grips)
            {
                draw.ScreenSquare(grip, 6f, color);
            }
        }

        return new HandleInteraction(activeId == id, hotId == id, change);
    }

    public bool Button(
        ulong id,
        Vector3 position,
        float sizePx = 10f,
        ToolPointerEvent? pointer = null,
        ToolDrawContext? draw = null)
    {
        var clicked = false;
        if (pointer is { } ev)
        {
            var hit = HitPoint(ev.Position, ev.ViewProjection, ev.ViewSize, position, MathF.Max(sizePx, 8f));
            switch (ev.Phase)
            {
                case ToolPointerPhase.Move:
                    UpdateHot(id, hit ? (byte)1 : (byte)0);
                    break;
                case ToolPointerPhase.Down when ev.Button == ToolPointerButton.Primary && hit:
                    hotId = id;
                    clicked = true;
                    break;
            }
        }

        if (draw is not null)
        {
            var color = PartColor(false, hotId == id, AccentColor, AccentHoverColor);
            draw.ScreenSquare(position, MathF.Max(sizePx, 4f), color);
        }

        return clicked;
    }

    private void UpdateHot(ulong id, byte part)
    {
        if (part != 0)
        {
            hotId = id;
            hotPart = part;
        }
        else if (hotId == id)
        {
            hotId = null;
            hotPart = 0;
        }
    }

    private static Color PartColor(bool active, bool hot, Color fallback, Color hover) =>
        active ? ActiveColor : hot ? hover : fallback;

    private static Color Srgb(byte red, byte green, byte blue) =>
        new(red / 255f, green / 255f, blue / 255f, 1f);

    private static Quaternion NormalizeQuat(Quaternion q)
    {
        var lenSq = q.LengthSquared();
        return float.IsFinite(lenSq) && lenSq > 0f ? Quaternion.Normalize(q) : Quaternion.Identity;
    }

    private static float DrawScale(ToolDrawContext draw, Vector3 at, float targetPx)
    {
        var perPx = draw.PixelsToWorld(at);
        return perPx > 1e-6f ? perPx * targetPx : targetPx * 0.015f;
    }

    private static float DpScale(Matrix4x4 vp, Vector2 viewSize, Vector3 at, float targetPx)
    {
        var clip = Vector4.Transform(new Vector4(at, 1f), vp);
        if (clip.W <= 1e-5f || viewSize.X <= 0f || !Matrix4x4.Invert(vp, out var inv))
        {
            return targetPx * 0.015f;
        }

        var ndc = new Vector3(clip.X, clip.Y, clip.Z) / clip.W;
        var beside = Vector4.Transform(new Vector4(ndc + new Vector3(2f / viewSize.X, 0f, 0f), 1f), inv);
        var perPx = Vector3.Distance(new Vector3(beside.X, beside.Y, beside.Z) / beside.W, at);
        return float.IsFinite(perPx) && perPx > 1e-6f ? perPx * targetPx : targetPx * 0.015f;
    }

    private static Vector2? WorldToScreen(Matrix4x4 vp, Vector2 viewSize, Vector3 world)
    {
        var clip = Vector4.Transform(new Vector4(world, 1f), vp);
        if (clip.W <= 1e-5f)
        {
            return null;
        }

        var ndc = new Vector3(clip.X, clip.Y, clip.Z) / clip.W;
        return new Vector2((ndc.X + 1f) * 0.5f * viewSize.X, (1f - ndc.Y) * 0.5f * viewSize.Y);
    }

    private static bool HitPoint(Vector2 cursor, Matrix4x4 vp, Vector2 viewSize, Vector3 world, float thresholdPx) =>
        WorldToScreen(vp, viewSize, world) is { } p && Vector2.Distance(cursor, p) <= thresholdPx;

    private static byte HitAxes(
        Vector2 cursor,
        Matrix4x4 vp,
        Vector2 viewSize,
        Vector3 origin,
        Vector3[] axes,
        float scale,
        float threshold)
    {
        if (WorldToScreen(vp, viewSize, origin) is not { } s0)
        {
            return 0;
        }

        byte bestPart = 0;
        var bestDist = threshold;
        for (var i = 0; i < axes.Length; i++)
        {
            if (WorldToScreen(vp, viewSize, origin + axes[i] * scale) is not { } s1)
            {
                continue;
            }

            var dist = PointSegmentDist(cursor, s0, s1);
            if (dist < bestDist)
            {
                bestDist = dist;
                bestPart = (byte)(i + 1);
            }
        }

        return bestPart;
    }

    private static byte HitRings(
        Vector2 cursor,
        Matrix4x4 vp,
        Vector2 viewSize,
        Vector3 origin,
        Vector3[] axes,
        float radius,
        float threshold)
    {
        byte bestPart = 0;
        var bestDist = threshold;
        const int Segs = 32;
        for (var i = 0; i < axes.Length; i++)
        {
            var (u, v) = OrthonormalPair(axes[i]);
            var prev = WorldToScreen(vp, viewSize, origin + u * radius);
            for (var s = 1; s <= Segs; s++)
            {
                var ang = MathF.Tau * (s / (float)Segs);
                var pt = origin + (u * MathF.Cos(ang) + v * MathF.Sin(ang)) * radius;
                var cur = WorldToScreen(vp, viewSize, pt);
                if (prev is { } a && cur is { } b)
                {
                    var dist = PointSegmentDist(cursor, a, b);
                    if (dist < bestDist)
                    {
                        bestDist = dist;
                        bestPart = (byte)(i + 1);
                    }
                }
                prev = cur;
            }
        }

        return bestPart;
    }

    private static float PointSegmentDist(Vector2 p, Vector2 a, Vector2 b)
    {
        var ab = b - a;
        var lenSq = ab.LengthSquared();
        if (lenSq < 1e-6f)
        {
            return Vector2.Distance(p, a);
        }

        var t = Math.Clamp(Vector2.Dot(p - a, ab) / lenSq, 0f, 1f);
        return Vector2.Distance(p, a + ab * t);
    }

    private static Vector3 ProjectRayOntoAxis(Vector3 rayO, Vector3 rayD, Vector3 origin, Vector3 axis)
    {
        var w0 = rayO - origin;
        var a = Vector3.Dot(rayD, rayD);
        var b = Vector3.Dot(rayD, axis);
        var c = Vector3.Dot(axis, axis);
        var d = Vector3.Dot(rayD, w0);
        var e = Vector3.Dot(axis, w0);
        var denom = a * c - b * b;
        if (MathF.Abs(denom) < 1e-8f)
        {
            return origin + axis * (e / MathF.Max(c, 1e-6f));
        }

        var s = (a * e - b * d) / denom;
        return origin + axis * s;
    }

    private static Vector3? ProjectRayOntoPlane(Vector3 rayO, Vector3 rayD, Vector3 origin, Vector3 normal)
    {
        if (normal.LengthSquared() < 1e-8f)
        {
            return null;
        }

        var n = Vector3.Normalize(normal);
        var denom = Vector3.Dot(rayD, n);
        if (MathF.Abs(denom) < 1e-5f)
        {
            return null;
        }

        var t = Vector3.Dot(origin - rayO, n) / denom;
        return rayO + rayD * t;
    }

    private static void DrawDisc(ToolDrawContext draw, Vector3 center, Vector3 normal, float radius, Color color)
    {
        var (u, v) = OrthonormalPair(normal);
        const int Segs = 32;
        var prev = center + u * radius;
        for (var i = 1; i <= Segs; i++)
        {
            var ang = MathF.Tau * (i / (float)Segs);
            var next = center + (u * MathF.Cos(ang) + v * MathF.Sin(ang)) * radius;
            draw.Line(prev, next, color);
            prev = next;
        }
    }

    private static (Vector3 U, Vector3 V) OrthonormalPair(Vector3 axis)
    {
        var n = axis.LengthSquared() > 1e-8f ? Vector3.Normalize(axis) : Vector3.UnitY;
        var reference = MathF.Abs(n.X) < 0.9f ? Vector3.UnitX : Vector3.UnitY;
        var u = Vector3.Normalize(Vector3.Cross(reference, n));
        var v = Vector3.Cross(n, u);
        return (u, v);
    }

    private static float AngleInPlane(Vector3 v, Vector3 axis)
    {
        var (u, w) = OrthonormalPair(axis);
        return MathF.Atan2(Vector3.Dot(v, w), Vector3.Dot(v, u));
    }

    private static float WrapAnglePi(float angle)
    {
        var tau = MathF.Tau;
        return ((angle + MathF.PI) % tau + tau) % tau - MathF.PI;
    }
}
