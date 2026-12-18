using Acacia.Engine.Window;

namespace Acacia.Engine.Audio;

/// <summary>How a spectrum tap analyzes.</summary>
public readonly record struct AudioSpectrumOptions
{
    public AudioSpectrumOptions() { }

    /// <summary>
    /// Samples per analysis, a power of two in 128..16384. A longer window tells nearby frequencies apart; a shorter
    /// one
    /// follows changes sooner.
    /// </summary>
    public int WindowSize { get; init; } = 2048;
    public AudioSpectrumWindow Window { get; init; } = AudioSpectrumWindow.Hann;

    /// <summary>Samples between analyses, at most the window; 0 takes half the window.</summary>
    public int HopSize { get; init; } = 0;

    /// <summary>Include bins centered at or above this frequency.</summary>
    public float MinHz { get; init; } = 0f;

    /// <summary>Include bins centered at or below this frequency; null uses Nyquist.</summary>
    public float? MaxHz { get; init; }
}
