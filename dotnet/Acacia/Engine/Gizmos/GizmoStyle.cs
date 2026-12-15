#nullable enable

using System;
using Acacia.Engine.Mathematics;

namespace Acacia.Engine;

/// <summary>Depth testing mode for gizmo primitives.</summary>
public enum GizmoDepthMode : byte
{
    DepthTested = 0,
    Occluded = 1,
    Overlay = 2,
}

/// <summary>Stroke pattern applied to gizmo lines and wireframes.</summary>
public enum GizmoLineStyle : byte
{
    Solid = 0,
    Dashed = 1,
    Dotted = 2,
}

/// <summary>Polyline corner join style.</summary>
public enum GizmoLineJoin : byte
{
    Miter = 0,
    Bevel = 1,
    Round = 2,
}

/// <summary>Endpoint decoration placed on open lines and rays.</summary>
public enum GizmoCap : byte
{
    None = 0,
    Arrow = 1,
    Dot = 2,
    Tick = 3,
    Diamond = 4,
}

/// <summary>Screen-space billboard marker glyph shape.</summary>
public enum GizmoMarkerShape : byte
{
    Dot = 0,
    Ring = 1,
    Diamond = 2,
    Cross = 3,
    Square = 4,
    SquareOutline = 5,
}

/// <summary>Logical visibility and styling group identifier for gizmos.</summary>
public readonly record struct GizmoGroup(ushort Value)
{
    public static readonly GizmoGroup General = new(0);
    public static readonly GizmoGroup Physics = new(1);
    public static readonly GizmoGroup Navigation = new(2);
    public static readonly GizmoGroup Lighting = new(3);
    public static readonly GizmoGroup Audio = new(4);
    public static readonly GizmoGroup Terrain = new(5);
    public static readonly GizmoGroup Animation = new(6);
    public static readonly GizmoGroup Cameras = new(7);
    public static readonly GizmoGroup Particles = new(8);
    public static readonly GizmoGroup UI = new(9);
    public static readonly GizmoGroup Gameplay = new(10);
    public static readonly GizmoGroup EditorHandles = new(11);
    public const ushort UserStart = 100;

    /// <summary>Create a user-defined gizmo group starting at <see cref="UserStart"/>.</summary>
    public static GizmoGroup User(ushort offset) => checked(new GizmoGroup((ushort)(UserStart + offset)));
}

/// <summary>Hierarchical drawing style applied by <see cref="Gizmos2D"/> and <see cref="Gizmos3D"/>.</summary>
public readonly record struct GizmoStyle
{
    public Color Color { get; init; }
    public float LineWidthPx { get; init; }
    public GizmoDepthMode DepthMode { get; init; }
    public GizmoLineStyle LineStyle { get; init; }
    public GizmoLineJoin Join { get; init; }
    public GizmoCap Cap { get; init; }
    public float DashPeriodPx { get; init; }
    public float DurationSeconds { get; init; }
    public float OccludedAlpha { get; init; }
    public GizmoGroup Group { get; init; }
    public uint LayerMask { get; init; }

    /// <summary>Default single-frame, 1.5px solid depth-tested gizmo style.</summary>
    public static GizmoStyle Default { get; } = new();

    public GizmoStyle()
    {
        Color = Color.White;
        LineWidthPx = 1.5f;
        DepthMode = GizmoDepthMode.DepthTested;
        LineStyle = GizmoLineStyle.Solid;
        Join = GizmoLineJoin.Miter;
        Cap = GizmoCap.None;
        DashPeriodPx = 12f;
        DurationSeconds = 0f;
        OccludedAlpha = 0.25f;
        Group = GizmoGroup.General;
        LayerMask = uint.MaxValue;
    }

    public GizmoStyle WithColor(Color color) => this with { Color = color };

    public GizmoStyle WithLineWidth(float lineWidthPx)
    {
        RuntimeReferenceGuards.RequirePositive(lineWidthPx, nameof(lineWidthPx));
        return this with { LineWidthPx = MathF.Max(lineWidthPx, 0.25f) };
    }

    public GizmoStyle WithDepthMode(GizmoDepthMode depthMode, float? occludedAlpha = null)
    {
        EnumGuards.ThrowIfUndefined(depthMode, nameof(depthMode));
        float resolvedAlpha = occludedAlpha ?? OccludedAlpha;
        GizmoValidation.RequireUnitInterval(resolvedAlpha, nameof(occludedAlpha));
        return this with { DepthMode = depthMode, OccludedAlpha = resolvedAlpha };
    }

    public GizmoStyle WithLineStyle(GizmoLineStyle lineStyle)
    {
        EnumGuards.ThrowIfUndefined(lineStyle, nameof(lineStyle));
        return this with { LineStyle = lineStyle };
    }

    public GizmoStyle WithJoin(GizmoLineJoin join)
    {
        EnumGuards.ThrowIfUndefined(join, nameof(join));
        return this with { Join = join };
    }

    public GizmoStyle WithCap(GizmoCap cap)
    {
        EnumGuards.ThrowIfUndefined(cap, nameof(cap));
        return this with { Cap = cap };
    }

    public GizmoStyle WithDashPeriod(float dashPeriodPx)
    {
        RuntimeReferenceGuards.RequirePositive(dashPeriodPx, nameof(dashPeriodPx));
        return this with { DashPeriodPx = MathF.Max(dashPeriodPx, 1f) };
    }

    public GizmoStyle WithDuration(float durationSeconds)
    {
        RuntimeReferenceGuards.RequireNonNegative(durationSeconds, nameof(durationSeconds));
        return this with { DurationSeconds = durationSeconds };
    }

    public GizmoStyle WithOccludedAlpha(float occludedAlpha)
    {
        GizmoValidation.RequireUnitInterval(occludedAlpha, nameof(occludedAlpha));
        return this with { OccludedAlpha = occludedAlpha };
    }

    public GizmoStyle WithGroup(GizmoGroup group) => this with { Group = group };

    public GizmoStyle WithLayerMask(uint layerMask) => this with { LayerMask = layerMask };
}

internal static class GizmoValidation
{
    internal static void RequireUnitInterval(float value, string paramName)
    {
        RuntimeReferenceGuards.RequireFinite(value, paramName);
        if (value is < 0f or > 1f)
            throw new ArgumentOutOfRangeException(paramName, value, $"{paramName} must be in [0, 1].");
    }
}

/// <summary>Global and per-group configuration for runtime gizmo visibility and style scaling.</summary>
public static class GizmoConfig
{
    public static bool Enabled
    {
        get
        {
            unsafe
            {
                byte value = 0;
                NativeErrors.ThrowIfFailed(
                    NativeMethods.acacia_gizmos_get_enabled((IntPtr)(&value)),
                    "GizmoConfig.Enabled get failed");
                return RuntimeReferenceGuards.ReadBoolByte(value, nameof(Enabled));
            }
        }
        set
        {
            NativeErrors.ThrowIfFailed(
                NativeMethods.acacia_gizmos_set_enabled(value ? (byte)1 : (byte)0),
                "GizmoConfig.Enabled set failed");
        }
    }

    public static void SetGroupEnabled(GizmoGroup group, bool enabled)
    {
        NativeErrors.ThrowIfFailed(
            NativeMethods.acacia_gizmos_set_group_enabled(group.Value, enabled ? (byte)1 : (byte)0),
            "GizmoConfig.SetGroupEnabled failed");
    }

    public static bool IsGroupEnabled(GizmoGroup group)
    {
        unsafe
        {
            byte value = 0;
            NativeErrors.ThrowIfFailed(
                NativeMethods.acacia_gizmos_get_group_enabled(group.Value, (IntPtr)(&value)),
                "GizmoConfig.IsGroupEnabled failed");
            return RuntimeReferenceGuards.ReadBoolByte(value, nameof(IsGroupEnabled));
        }
    }

    public static void SetGroupStyle(
        GizmoGroup group,
        float lineWidthScale,
        float opacity,
        GizmoDepthMode? depthOverride = null,
        float occludedAlpha = 0.25f)
    {
        RuntimeReferenceGuards.RequirePositive(lineWidthScale, nameof(lineWidthScale));
        GizmoValidation.RequireUnitInterval(opacity, nameof(opacity));
        GizmoValidation.RequireUnitInterval(occludedAlpha, nameof(occludedAlpha));
        int rawDepth = -1;
        if (depthOverride.HasValue)
        {
            EnumGuards.ThrowIfUndefined(depthOverride.Value, nameof(depthOverride));
            rawDepth = (int)depthOverride.Value;
        }
        NativeErrors.ThrowIfFailed(
            NativeMethods.acacia_gizmos_set_group_style(
                group.Value, lineWidthScale, opacity, rawDepth, occludedAlpha),
            "GizmoConfig.SetGroupStyle failed");
    }

    public static void Clear()
    {
        NativeErrors.ThrowIfFailed(NativeMethods.acacia_gizmos_clear(), "GizmoConfig.Clear failed");
    }
}
