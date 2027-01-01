#nullable enable

namespace Acacia.Engine.Lighting3D;

/// <summary>Controls how a 3D light splits its contribution between realtime rendering and baked GI.</summary>
public enum LightBakeMode : byte
{
    /// <summary>
    /// Direct light, shadows, and volumetrics are rendered dynamically at runtime, while indirect
    /// bounce light is baked into lightmaps and probe volumes.
    /// </summary>
    Mixed = 0,

    /// <summary>
    /// Direct light, shadows, and volumetrics are rendered dynamically at runtime. Ignored by
    /// offline lightmap and probe volume bakes.
    /// </summary>
    Realtime = 1,

    /// <summary>
    /// Both direct and indirect bounce light are baked into lightmaps and probe volumes. Skipped
    /// at runtime (no GPU light upload, shadow slots, contact shadows, or volumetric scatter).
    /// </summary>
    Baked = 2,
}
