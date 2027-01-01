#nullable enable
using System.Numerics;
using Acacia.Editor.World;
using Acacia.Engine;
using Terrain3DComponent = Acacia.Engine.Terrain3D.Terrain3D;

namespace Acacia.Editor.Terrain3D;

/// <summary>
/// Static editor-only API for authoring 3D terrain through the editor session.
/// </summary>
/// <remarks>
/// <para>
/// Every method accepts a world-space <c>position</c> and <c>radius</c>, converts them through the
/// target node's full 3D world transform in the editor host, and records an atomic multi-tile edit
/// through <see cref="Undo.EditorUndo"/>. Calls while Play is active are refused with
/// <see cref="InvalidOperationException"/>.
/// </para>
/// </remarks>
public static class Terrain3DEditor
{
    internal const string PlayRefusalMessage = "3D terrain editing is refused while Play is active. Stop Play first.";

    /// <summary>
    /// Set the absolute world-space height of every vertex within <paramref name="radius"/>
    /// (default <c>1.0</c> m) of <paramref name="position"/> using constant falloff.
    /// </summary>
    public static void SetHeight(NodeRef terrain, Vector3 position, float height, float radius = 1.0f)
    {
        EnsureEditMode();
        EditorApi.RequireBridge();
        ValidateTargetAndPosition(terrain, position);
        ValidateRadius(radius);
        ValidateFinite(height, nameof(height));
        EditorApi.Invoke(
            RouteIds.EDITOR_SESSION_TERRAIN3D_APPLY_BRUSH,
            EditorApi.Arg("node", terrain),
            EditorApi.Arg("operation", "setHeight"),
            EditorApi.Arg("position", position),
            EditorApi.Arg("radius", radius),
            EditorApi.Arg("height", height)
        );
    }

    /// <summary>
    /// Add <paramref name="delta"/> world-space metres to heights within <paramref name="radius"/>
    /// of <paramref name="position"/> (positive raises, negative lowers), weighted by
    /// <paramref name="falloff"/>.
    /// </summary>
    public static void AddHeight(
        NodeRef terrain,
        Vector3 position,
        float delta,
        float radius,
        Terrain3DFalloff falloff = Terrain3DFalloff.Smooth
    )
    {
        EnsureEditMode();
        EditorApi.RequireBridge();
        ValidateTargetAndPosition(terrain, position);
        ValidateRadius(radius);
        ValidateFinite(delta, nameof(delta));
        ValidateFalloff(falloff);
        EditorApi.Invoke(
            RouteIds.EDITOR_SESSION_TERRAIN3D_APPLY_BRUSH,
            EditorApi.Arg("node", terrain),
            EditorApi.Arg("operation", "addHeight"),
            EditorApi.Arg("position", position),
            EditorApi.Arg("radius", radius),
            EditorApi.Arg("delta", delta),
            EditorApi.Arg("falloff", (float)falloff)
        );
    }

    /// <summary>
    /// Smooth terrain heights within <paramref name="radius"/> of <paramref name="position"/> by
    /// blending each vertex toward its 8-neighbour average scaled by <paramref name="strength"/>
    /// (<c>[0, 1]</c>) and <paramref name="falloff"/>.
    /// </summary>
    public static void Smooth(
        NodeRef terrain,
        Vector3 position,
        float radius,
        float strength,
        Terrain3DFalloff falloff = Terrain3DFalloff.Smooth
    )
    {
        EnsureEditMode();
        EditorApi.RequireBridge();
        ValidateTargetAndPosition(terrain, position);
        ValidateRadius(radius);
        ValidateStrength(strength);
        ValidateFalloff(falloff);
        EditorApi.Invoke(
            RouteIds.EDITOR_SESSION_TERRAIN3D_APPLY_BRUSH,
            EditorApi.Arg("node", terrain),
            EditorApi.Arg("operation", "smooth"),
            EditorApi.Arg("position", position),
            EditorApi.Arg("radius", radius),
            EditorApi.Arg("strength", strength),
            EditorApi.Arg("falloff", (float)falloff)
        );
    }

    /// <summary>
    /// Flatten terrain heights within <paramref name="radius"/> of <paramref name="position"/>
    /// toward world-space <paramref name="targetHeight"/>. <paramref name="strength"/>
    /// (<c>[0, 1]</c>) scales the blend toward <paramref name="targetHeight"/>, and
    /// <paramref name="falloff"/> shapes the edge.
    /// </summary>
    public static void Flatten(
        NodeRef terrain,
        Vector3 position,
        float targetHeight,
        float radius,
        float strength,
        Terrain3DFalloff falloff = Terrain3DFalloff.Smooth
    )
    {
        EnsureEditMode();
        EditorApi.RequireBridge();
        ValidateTargetAndPosition(terrain, position);
        ValidateRadius(radius);
        ValidateFinite(targetHeight, nameof(targetHeight));
        ValidateStrength(strength);
        ValidateFalloff(falloff);
        EditorApi.Invoke(
            RouteIds.EDITOR_SESSION_TERRAIN3D_APPLY_BRUSH,
            EditorApi.Arg("node", terrain),
            EditorApi.Arg("operation", "flatten"),
            EditorApi.Arg("position", position),
            EditorApi.Arg("radius", radius),
            EditorApi.Arg("targetHeight", targetHeight),
            EditorApi.Arg("strength", strength),
            EditorApi.Arg("falloff", (float)falloff)
        );
    }

    /// <summary>
    /// Paint splatmap layer <paramref name="layerIndex"/> within <paramref name="radius"/> of
    /// <paramref name="position"/>, scaled by <paramref name="strength"/> (<c>[0, 1]</c>) and
    /// <paramref name="falloff"/>.
    /// <paramref name="layerIndex"/> must be in <c>[0, Terrain3D.MaxLayers)</c>; bounds against the
    /// terrain asset's configured layer count are validated by the editor host.
    /// </summary>
    public static void Paint(
        NodeRef terrain,
        Vector3 position,
        int layerIndex,
        float radius,
        float strength,
        Terrain3DFalloff falloff = Terrain3DFalloff.Smooth
    )
    {
        EnsureEditMode();
        EditorApi.RequireBridge();
        ValidateTargetAndPosition(terrain, position);
        ValidateRadius(radius);
        ValidateStrength(strength);
        ValidateFalloff(falloff);
        if (layerIndex < 0)
        {
            throw new ArgumentOutOfRangeException(nameof(layerIndex), "layerIndex must be non-negative");
        }

        if (layerIndex >= Terrain3DComponent.MaxLayers)
        {
            throw new ArgumentOutOfRangeException(
                nameof(layerIndex),
                $"layerIndex {layerIndex} exceeds Terrain3D.MaxLayers ({Terrain3DComponent.MaxLayers})."
            );
        }

        EditorApi.Invoke(
            RouteIds.EDITOR_SESSION_TERRAIN3D_APPLY_BRUSH,
            EditorApi.Arg("node", terrain),
            EditorApi.Arg("operation", "paint"),
            EditorApi.Arg("position", position),
            EditorApi.Arg("radius", radius),
            EditorApi.Arg("layerIndex", layerIndex),
            EditorApi.Arg("strength", strength),
            EditorApi.Arg("falloff", (float)falloff)
        );
    }

    /// <summary>
    /// Set (<paramref name="isHole"/> = <c>true</c>) or clear (<c>false</c>) terrain holes within
    /// <paramref name="radius"/> of <paramref name="position"/> using constant falloff.
    /// </summary>
    public static void SetHole(NodeRef terrain, Vector3 position, float radius, bool isHole)
    {
        EnsureEditMode();
        EditorApi.RequireBridge();
        ValidateTargetAndPosition(terrain, position);
        ValidateRadius(radius);
        EditorApi.Invoke(
            RouteIds.EDITOR_SESSION_TERRAIN3D_APPLY_BRUSH,
            EditorApi.Arg("node", terrain),
            EditorApi.Arg("operation", "setHole"),
            EditorApi.Arg("position", position),
            EditorApi.Arg("radius", radius),
            EditorApi.Arg("isHole", isHole)
        );
    }

    private static void EnsureEditMode()
    {
        if (Application.IsPlaying)
        {
            throw new InvalidOperationException(PlayRefusalMessage);
        }
    }

    private static void ValidateTargetAndPosition(NodeRef terrain, Vector3 position)
    {
        if (terrain.IsEmpty)
        {
            throw new ArgumentException("terrain node reference must not be empty", nameof(terrain));
        }

        if (!float.IsFinite(position.X) || !float.IsFinite(position.Y) || !float.IsFinite(position.Z))
        {
            throw new ArgumentException("position must contain only finite values", nameof(position));
        }
    }

    private static void ValidateRadius(float radius)
    {
        if (!float.IsFinite(radius) || radius <= 0.0f)
        {
            throw new ArgumentException("radius must be a positive finite number", nameof(radius));
        }
    }

    private static void ValidateFinite(float value, string parameterName)
    {
        if (!float.IsFinite(value))
        {
            throw new ArgumentException($"{parameterName} must be finite", parameterName);
        }
    }

    private static void ValidateStrength(float strength)
    {
        if (!float.IsFinite(strength) || strength < 0.0f || strength > 1.0f)
        {
            throw new ArgumentException("strength must be a finite number in [0, 1]", nameof(strength));
        }
    }

    private static void ValidateFalloff(Terrain3DFalloff falloff)
    {
        if (!Enum.IsDefined(falloff))
        {
            throw new ArgumentException("falloff must be a declared Terrain3DFalloff", nameof(falloff));
        }
    }
}
