namespace Acacia.Engine.Audio;

/// <summary>
/// The taper applied to a window before its transform. A taper trades the exact reading of a tone centered on a bin for
/// less leakage from tones between bins.
/// </summary>
public enum AudioSpectrumWindow : byte
{
    /// <summary>No taper: exact for tones centered on a bin, leaky otherwise.</summary>
    Rectangular = 0,

    /// <summary>The usual choice for a live display.</summary>
    Hann = 1,
    Hamming = 2,

    /// <summary>Three-term Blackman window.</summary>
    Blackman = 3,
    Triangle = 4,
    BlackmanHarris = 5,
}
