namespace Acacia.Engine.Audio;

public enum AudioTransitionLatePolicy : byte
{
    /// <summary>Keep the old source playing until destination streams are primed.</summary>
    WaitForReady = 0,

    /// <summary>Keep the outgoing fade deadline; late destination data can leave a silent gap.</summary>
    KeepDeadline = 1,
}
