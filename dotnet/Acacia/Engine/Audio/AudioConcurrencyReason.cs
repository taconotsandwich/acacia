namespace Acacia.Engine.Audio;

public enum AudioConcurrencyReason : byte
{
    CountLimit,
    RetriggerDelay,
    ProtectedMembers,
    Priority,
    Distance,
    UnknownGroup,
    EventLimit,
    HistoryCapacity,
    AdmissionCapacity,
}
