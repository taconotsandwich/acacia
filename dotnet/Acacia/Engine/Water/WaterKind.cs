#nullable enable

namespace Acacia.Engine.Water;

/// <summary>What body of water a <see cref="WaterSurface"/> is.</summary>
public enum WaterKind : byte
{
    /// <summary>Open water that covers the whole horizontal plane.</summary>
    Ocean = 0,

    /// <summary>
    /// Enclosed water that covers only its <see cref="WaterSurface.Footprint"/>, and
    /// whose waves the wind can raise only across it.
    /// </summary>
    Lake = 1,
}
