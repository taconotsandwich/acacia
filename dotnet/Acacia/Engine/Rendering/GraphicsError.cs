#nullable enable

namespace Acacia.Engine.Rendering;

/// <summary>Why a <see cref="Graphics"/> option or blit was refused.</summary>
public enum GraphicsError : byte
{
    /// <summary>The render scale is not finite or not above zero.</summary>
    InvalidRenderScale = 0,

    /// <summary>The brightness is not finite or not above zero.</summary>
    InvalidBrightness = 1,

    /// <summary>The blit names no source texture.</summary>
    NilBlitSource = 2,

    /// <summary>The blit reads the render texture it writes.</summary>
    SameBlitTarget = 3,

    /// <summary>The source texture was disposed.</summary>
    StaleBlitSource = 4,

    /// <summary>The destination render texture was disposed.</summary>
    StaleBlitDestination = 5,

    /// <summary>The source texture asset has not loaded.</summary>
    BlitAssetNotLoaded = 6,

    /// <summary>A blit cannot read or write a texture of this format or sample count.</summary>
    UnsupportedBlitTexture = 7,

    /// <summary>The world lacks something the call needs.</summary>
    MissingResource = 8,

    /// <summary>The GPU could not draw the blit.</summary>
    GpuUnavailable = 9,

    /// <summary>The camera renderers are not assembled, so they have no quality levels.</summary>
    RenderersNotAssembled = 10,

    /// <summary>The renderers have no such quality level.</summary>
    UnknownQualityLevel = 11,
}
