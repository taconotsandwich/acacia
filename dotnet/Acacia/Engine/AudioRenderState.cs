namespace Acacia.Engine;

internal enum AudioRenderState : byte
{
    Pending,
    Scheduled,
    Playing,
    Paused,
    Stopping,
    Finished,
    Stopped,
    Rejected,
    Evicted,
    Virtualized,
}
