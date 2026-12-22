namespace Acacia.Engine.Audio;

/// <summary>Where a voice is in its life on the render thread.</summary>
public enum AudioRenderState : byte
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
