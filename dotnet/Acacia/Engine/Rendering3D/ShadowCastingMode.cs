namespace Acacia.Engine.Rendering3D;

/// <summary>Controls how a mesh renderer participates in shadow-map and scene passes.</summary>
public enum ShadowCastingMode : byte
{
    /// <summary>
    /// Draws in scene passes and casts shadows with front-face culling on single-sided materials, so
    /// back faces write shadow depth. A single-sided surface with a single-sided material whose front
    /// faces the light casts nothing in this mode; use <see cref="TwoSided"/> for open or single-sided
    /// shadow casters. A double-sided material disables shadow culling and casts from both sides, as
    /// <see cref="TwoSided"/> does.
    /// </summary>
    On = 0,

    /// <summary>Draws in scene passes only and casts no shadows.</summary>
    Off = 1,

    /// <summary>
    /// Draws in scene passes and casts shadows with face culling disabled so both front and back faces
    /// write shadow depth. Single-sided geometry casts shadows regardless of which side faces the light.
    /// </summary>
    TwoSided = 2,

    /// <summary>
    /// Draws in shadow passes only (with front-face culling on single-sided materials and both sides on
    /// double-sided materials, matching <see cref="On"/>) and is omitted from scene passes, culling,
    /// depth, motion vectors, picking, and draw statistics.
    /// </summary>
    ShadowsOnly = 3,
}
