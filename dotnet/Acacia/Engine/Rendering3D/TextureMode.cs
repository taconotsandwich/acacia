#nullable enable

namespace Acacia.Engine.Rendering3D;

/// <summary>Controls how UV.x coordinates are computed along the ribbon length.</summary>
public enum TextureMode : byte
{
    /// <summary>UV.x stretches 0..1 across the entire line length.</summary>
    Stretch = 0,

    /// <summary>UV.x tiles based on world-space distance.</summary>
    Tile = 1,

    /// <summary>UV.x spans 0..1 within each segment.</summary>
    DistributePerSegment = 2,
}
