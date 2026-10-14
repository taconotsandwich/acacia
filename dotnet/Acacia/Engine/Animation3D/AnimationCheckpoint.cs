#nullable enable
namespace Acacia.Engine.Animation3D;

/// <summary>
/// Owned animation-only state and residency pins. Capture completes at the end of
/// an update; restore executes before the next simulation update. Does not capture
/// managed gameplay, event queues, parent transforms, or the physics world.
/// </summary>
public sealed class AnimationCheckpoint : IDisposable
{
    private readonly object _gate = new();
    private ulong _handle;
    internal AnimationCheckpoint(ulong handle) => _handle = handle;

    /// <summary>False while capture/restore is pending. Throws if the operation failed.</summary>
    public bool IsReady
    {
        get
        {
            lock (_gate)
            {
                ThrowIfDisposed();
                var status = NativeMethods.acacia_animation_checkpoint_status(_handle);
                if (status == StatusCode.NotReady) return false;
                AnimationRuntime.Check(status);
                return true;
            }
        }
    }

    /// <summary>
    /// Queue restore; poll IsReady for its result. Restore other simulation-owned
    /// state to the same boundary before the next update. Replayed animation tags
    /// are emitted again. Changed entities, skeletons or asset revisions reject restore.
    /// </summary>
    public void RequestRestore()
    {
        lock (_gate)
        {
            ThrowIfDisposed();
            AnimationRuntime.Check(NativeMethods.acacia_animation_checkpoint_restore(_handle));
        }
    }

    private void ThrowIfDisposed() => ObjectDisposedException.ThrowIf(_handle == 0, this);

    public void Dispose()
    {
        Release();
        GC.SuppressFinalize(this);
    }

    private void Release()
    {
        lock (_gate)
        {
            if (_handle == 0) return;
            NativeMethods.acacia_animation_checkpoint_release(_handle);
            _handle = 0;
        }
    }

    ~AnimationCheckpoint()
    {
        // Native teardown may precede finalization; it independently releases all pins.
        try { Release(); }
        catch { }
    }
}

public sealed partial class Animator3D
{
    /// <summary>Request an owned checkpoint of the completed update, usable from normal script callbacks.</summary>
    public unsafe AnimationCheckpoint CaptureCheckpoint()
    {
        ulong handle;
        AnimationRuntime.Check(NativeMethods.acacia_animator3d_capture_checkpoint(Entity.Inner, (nint)(&handle)));
        return new AnimationCheckpoint(handle);
    }
}
