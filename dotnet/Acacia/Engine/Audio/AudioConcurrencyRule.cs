namespace Acacia.Engine.Audio;

public enum AudioConcurrencyRule : byte
{
    PreventNew,
    StopOldest,
    StopFarthestThenPreventNew,
    StopFarthestThenOldest,
    StopLowestPriority,
    StopQuietest,
    StopLowestPriorityThenPreventNew,
}
