namespace Acacia.Engine.Audio;

/// <summary>How an HDR window falls back once the loudest voice drops.</summary>
public enum AudioHdrReleaseMode : byte
{
    /// <summary>The window falls 10 dB every release time.</summary>
    Linear,

    /// <summary>The window closes on its target with the release time as time constant.</summary>
    Exponential,
}
