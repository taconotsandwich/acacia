#nullable enable

namespace Acacia.Engine.Terrain3D;

/// <summary>Why a <see cref="Terrain3D"/> setting was refused.</summary>
public enum Terrain3DError : byte
{
    /// <summary>The clipmap levels are outside 1 through 16.</summary>
    ClipmapLevels = 0,

    /// <summary>The clipmap base resolution is outside 2 through 1024.</summary>
    ClipmapBaseResolution = 1,

    /// <summary>The collision resolution is neither 0 nor a power of two of at least 8.</summary>
    CollisionResolution = 2,

    /// <summary>The collision resolution exceeds the heightmap resolution.</summary>
    CollisionResolutionLimit = 3,

    /// <summary>A streaming distance is negative or not finite.</summary>
    StreamingDistance = 4,

    /// <summary>The load distance and the hysteresis margin add up to no finite distance.</summary>
    UnloadDistance = 5,

    /// <summary>The streaming configuration allows no tile to load.</summary>
    ZeroConcurrentLoads = 6,

    /// <summary>The world origin is not finite.</summary>
    NonFiniteWorldOrigin = 7,
}
