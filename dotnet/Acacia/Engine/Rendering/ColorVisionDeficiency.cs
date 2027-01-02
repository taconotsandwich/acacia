#nullable enable

namespace Acacia.Engine.Rendering;

/// <summary>The color vision deficiency <see cref="ColorVision"/> simulates or corrects for.</summary>
public enum ColorVisionDeficiency : byte
{
    /// <summary>The long-wavelength (red) cones are missing or shifted.</summary>
    Protanopia = 0,

    /// <summary>The medium-wavelength (green) cones are missing or shifted.</summary>
    Deuteranopia = 1,

    /// <summary>The short-wavelength (blue) cones are missing or shifted.</summary>
    Tritanopia = 2,
}
