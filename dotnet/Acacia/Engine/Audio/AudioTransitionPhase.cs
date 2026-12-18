namespace Acacia.Engine.Audio;

public enum AudioTransitionPhase : byte
{
    Preparing = 0,
    WaitingForData = 1,
    Scheduled = 2,
    Fading = 3,
    Started = 4,
    Cancelled = 5,
    Rejected = 6,
}
