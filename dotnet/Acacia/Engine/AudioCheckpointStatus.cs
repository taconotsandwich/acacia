namespace Acacia.Engine;

internal enum AudioCheckpointStatus
{
    Pending,
    Ready,
    Unavailable,
    CapacityExceeded,
    Discarded,
}
