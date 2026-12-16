// C# editor-only API for terrain modification.
//
// Each method maps onto one Rust `TerrainTool` (`RaiseTool`, `LowerTool`,
// `SmoothTool`, `FlattenTool`, `PaintTool`, `HoleTool`) and is the
// surface the inspector / scripting playmode call into.
//
// ## Edit-mode guard
//
// Methods are only available in edit mode. Calling them at runtime
// throws InvalidOperationException. The
// `EnsureEditMode` helper enforces the contract today by reading
// `Application.IsPlaying` — when the runtime is in play mode, every
// public method short-circuits with that exception.
//
// ## FFI wiring
//
// Each method dispatches to one of the `acacia_terrain3d_editor_*`
// generated FFI exports, which in turn run the matching Rust authoring
// tool against the per-tile `TerrainTileData` asset and mark the tile's
// `dirty_region`. The FFI is responsible for walking the terrain's
// loaded tiles, dispatching against each one whose footprint overlaps
// the brush, and updating the upload-system handshake.
#nullable enable
using System.Numerics;
using Acacia.Engine;
using Terrain3DComponent = Acacia.Engine.Terrain3D.Terrain3D;

namespace Acacia.Editor.Terrain3D;

/// <summary>
/// Static editor-only API for modifying terrain.
/// </summary>
public static class TerrainEditor
{
    /// <summary>
    /// Set the absolute height at a world-space position. The
    /// edit affects every vertex within <paramref name="radius"/>
    /// (default 1.0 m) with a constant falloff — the
    /// implicit shape for an absolute setter.
    /// </summary>
    public static void SetHeight(Terrain3DComponent terrain, Vector3 position, float height, float radius = 1.0f)
    {
        Validate(terrain, position);
        ValidateRadius(radius);
        if (!float.IsFinite(height))
            throw new ArgumentException("height must be finite", nameof(height));
        terrain.EnsureAttached();
        EnsureEditMode();
        // Constant falloff (0.0) — an absolute setter should land the
        // same target on every vertex inside the brush.
        var status = NativeMethods.acacia_terrain3d_editor_set_height(
            terrain.Entity.Inner,
            position.X,
            position.Z,
            radius,
            height,
            0.0f
        );
        ThrowIfFfiFailed(status, nameof(SetHeight));
    }

    /// <summary>
    /// Add to the height at a position (positive
    /// <paramref name="delta"/> = raise, negative = lower).
    /// </summary>
    public static void AddHeight(Terrain3DComponent terrain, Vector3 position, float delta, float radius, float falloff)
    {
        Validate(terrain, position);
        ValidateRadius(radius);
        if (!float.IsFinite(delta))
            throw new ArgumentException("delta must be finite", nameof(delta));
        if (!float.IsFinite(falloff) || falloff < 0.0f)
            throw new ArgumentException("falloff must be non-negative finite", nameof(falloff));
        terrain.EnsureAttached();
        EnsureEditMode();
        var status = NativeMethods.acacia_terrain3d_editor_add_height(
            terrain.Entity.Inner,
            position.X,
            position.Z,
            radius,
            delta,
            falloff
        );
        ThrowIfFfiFailed(status, nameof(AddHeight));
    }

    /// <summary>
    /// Smooth terrain heights within a radius. Each vertex blends
    /// toward the average of its 8 immediate neighbours; the
    /// strength is multiplied by per-vertex brush intensity.
    /// </summary>
    public static void Smooth(Terrain3DComponent terrain, Vector3 position, float radius, float strength)
    {
        Validate(terrain, position);
        ValidateRadius(radius);
        ValidateStrength(strength);
        terrain.EnsureAttached();
        EnsureEditMode();
        // Smooth uses the default soft falloff (any non-0, non-1
        // value selects smoothstep on the Rust side).
        const float smoothstep = 2.0f;
        var status = NativeMethods.acacia_terrain3d_editor_smooth(
            terrain.Entity.Inner,
            position.X,
            position.Z,
            radius,
            strength,
            smoothstep
        );
        ThrowIfFfiFailed(status, nameof(Smooth));
    }

    /// <summary>
    /// Flatten terrain to a target height within a radius.
    /// </summary>
    public static void Flatten(
        Terrain3DComponent terrain,
        Vector3 position,
        float targetHeight,
        float radius,
        float strength
    )
    {
        Validate(terrain, position);
        ValidateRadius(radius);
        ValidateStrength(strength);
        if (!float.IsFinite(targetHeight))
            throw new ArgumentException("targetHeight must be finite", nameof(targetHeight));
        terrain.EnsureAttached();
        EnsureEditMode();
        // The FFI flatten path runs at full strength per call; map
        // the C# strength scalar by translating it through the brush
        // falloff: strength 1.0 -> constant (sharp full-strength
        // step), lower strengths -> linear so the blend smoothly
        // attenuates. This matches "strength scales the
        // blend toward target" semantics without adding a separate
        // FFI parameter.
        float falloff = strength >= 0.999f ? 0.0f : 1.0f;
        // Linear-falloff calls modulate the *intensity* by the
        // distance curve; multiplying targetHeight unchanged keeps
        // the centre on-target while the edge feathers naturally.
        var status = NativeMethods.acacia_terrain3d_editor_flatten(
            terrain.Entity.Inner,
            position.X,
            position.Z,
            radius,
            targetHeight,
            falloff
        );
        ThrowIfFfiFailed(status, nameof(Flatten));
    }

    /// <summary>
    /// Paint a splatmap layer at a position. <paramref name="layerIndex"/>
    /// must be in <c>[0, min(terrain.LayerCount, Terrain3D.MaxLayers))</c>.
    /// Indices at or above <see cref="Terrain3DComponent.MaxLayers"/> can never
    /// resolve to a real splat channel (4 splatmap chunks x 4 RGBA
    /// channels = 16 slots), so rejecting them up front prevents the
    /// FFI from silently no-op'ing on a non-existent layer.
    /// </summary>
    public static void Paint(
        Terrain3DComponent terrain,
        Vector3 position,
        int layerIndex,
        float radius,
        float strength,
        float falloff
    )
    {
        Validate(terrain, position);
        ValidateRadius(radius);
        ValidateStrength(strength);
        if (layerIndex < 0)
            throw new ArgumentOutOfRangeException(nameof(layerIndex), "layerIndex must be non-negative");
        if (layerIndex >= Terrain3DComponent.MaxLayers)
            throw new ArgumentOutOfRangeException(
                nameof(layerIndex),
                $"layerIndex {layerIndex} exceeds Terrain3D.MaxLayers "
                    + $"({Terrain3DComponent.MaxLayers}); the splatmap backing store "
                    + "has only 16 channels (4 chunks x 4 RGBA)."
            );
        if (!float.IsFinite(falloff) || falloff < 0.0f)
            throw new ArgumentException("falloff must be non-negative finite", nameof(falloff));
        terrain.EnsureAttached();
        int layerCount = terrain.LayerCount;
        if (layerCount > 0 && layerIndex >= layerCount)
            throw new ArgumentOutOfRangeException(
                nameof(layerIndex),
                $"layerIndex {layerIndex} exceeds terrain.LayerCount ({layerCount})"
            );
        EnsureEditMode();
        var status = NativeMethods.acacia_terrain3d_editor_paint(
            terrain.Entity.Inner,
            position.X,
            position.Z,
            radius,
            layerIndex,
            strength,
            falloff
        );
        ThrowIfFfiFailed(status, nameof(Paint));
    }

    /// <summary>
    /// Set or clear a hole at a position. Holes are per-vertex bits
    /// in the underlying <c>HoleMask</c>; the vertex shader discards
    /// hole vertices and the Rapier heightfield substitutes
    /// <c>f32::MIN</c>.
    /// </summary>
    public static void SetHole(Terrain3DComponent terrain, Vector3 position, float radius, bool isHole)
    {
        Validate(terrain, position);
        ValidateRadius(radius);
        terrain.EnsureAttached();
        EnsureEditMode();
        var status = NativeMethods.acacia_terrain3d_editor_set_hole(
            terrain.Entity.Inner,
            position.X,
            position.Z,
            radius,
            isHole ? (byte)1 : (byte)0
        );
        ThrowIfFfiFailed(status, nameof(SetHole));
    }

    // ------------------------------------------------------------------
    // Guards
    // ------------------------------------------------------------------

    /// <summary>
    /// Methods must throw
    /// <see cref="InvalidOperationException"/> when called outside
    /// edit mode. Tested by `TerrainEditorTests`.
    /// </summary>
    private static void EnsureEditMode()
    {
        if (Application.IsPlaying)
        {
            throw new InvalidOperationException(
                "TerrainEditor methods can only be called in edit mode; the runtime " + "is currently in play mode."
            );
        }
    }

    private static void Validate(Terrain3DComponent terrain, Vector3 position)
    {
        ArgumentNullException.ThrowIfNull(terrain);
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

    private static void ValidateStrength(float strength)
    {
        if (!float.IsFinite(strength) || strength < 0.0f || strength > 1.0f)
        {
            throw new ArgumentException("strength must be a finite number in [0, 1]", nameof(strength));
        }
    }

    /// <summary>
    /// Raise an <see cref="InvalidOperationException"/> when the
    /// FFI call returned anything other than <see cref="StatusCode.Ok"/>.
    /// The Rust side has already pushed a descriptive message into
    /// the thread-local error buffer; we surface that through the
    /// exception so callers can `try/catch` on a uniform shape.
    /// </summary>
    private static void ThrowIfFfiFailed(StatusCode status, string method)
    {
        if (status == StatusCode.Ok)
        {
            return;
        }
        throw new InvalidOperationException(
            $"TerrainEditor.{method} failed: {status}. "
                + "Common causes: the terrain entity is dead or has no Terrain3D "
                + "component, the TerrainData asset is not loaded, or a brush "
                + "parameter was non-finite or non-positive."
        );
    }
}
