namespace Acacia.Engine.Audio;

/// <summary>Operating-system ownership of audio, independent of the application's mixer pause.</summary>
public enum AudioSessionState : byte
{
    Active = 0,
    Interrupted = 1,
    ResumeRequired = 2,
    Resuming = 3,

    /// <summary>
    /// The platform media service is unavailable; wait for ResumeRequired before requesting activation.
    /// </summary>
    Unavailable = 4,
}
