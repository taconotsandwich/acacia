#nullable enable

namespace Acacia.Engine.Gizmos;

/// <summary>
/// How the scene's depth hides a gizmo: <see cref="DepthTested"/>, which
/// <c>default</c> is too, <see cref="Occluded"/> or <see cref="Overlay"/>.
/// </summary>
public readonly record struct GizmoDepthMode
{
    private const byte TagDepthTested = 0;
    private const byte TagOccluded = 1;
    private const byte TagOverlay = 2;

    private GizmoDepthMode(byte tag, float? occludedAlpha = null)
    {
        Tag = tag;
        OccludedAlpha = occludedAlpha;
    }

    /// <summary>Hidden where the scene is in front of it.</summary>
    public static GizmoDepthMode DepthTested { get; } = new(TagDepthTested);

    /// <summary>Drawn over the scene whatever is in front of it.</summary>
    public static GizmoDepthMode Overlay { get; } = new(TagOverlay);

    /// <summary>
    /// Still visible where the scene is in front of it, with its alpha multiplied there by
    /// <paramref name="alpha"/>, from 0 to 1.
    /// </summary>
    public static GizmoDepthMode Occluded(float alpha)
    {
        GizmoValidation.RequireUnitInterval(alpha, nameof(alpha));
        return new GizmoDepthMode(TagOccluded, alpha);
    }

    /// <summary>The alpha given to <see cref="Occluded"/>; null for the other modes.</summary>
    public float? OccludedAlpha { get; }

    internal byte Tag { get; }

    public override string ToString() =>
        Tag switch
        {
            TagDepthTested => nameof(DepthTested),
            TagOverlay => nameof(Overlay),
            _ => $"{nameof(Occluded)}({OccludedAlpha})",
        };
}
