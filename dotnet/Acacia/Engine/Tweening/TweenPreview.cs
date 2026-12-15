using System.Runtime.InteropServices;

namespace Acacia.Engine.Tweening;

/// <summary>Silent native sampling with restoration of surviving target fields.</summary>
public sealed class TweenPreview : IDisposable
{
    private readonly PreviewLease _lease;
    private bool _restored;

    private TweenPreview(ulong leaseId) => _lease = new(leaseId);

    public static TweenPreview Begin(TweenClip clip) => Begin(clip, new TweenBindings());

    public static unsafe TweenPreview Begin(TweenClip clip, TweenBindings bindings)
    {
        ArgumentNullException.ThrowIfNull(clip);
        ArgumentNullException.ThrowIfNull(bindings);
        var callbacks = new List<ulong>();
        ulong leaseId = 0;
        try
        {
            var buffer = TweenClipBridge.Encode(clip, bindings, callbacks, preview: true);
            fixed (byte* bytes = buffer.WrittenSpan)
                TweenLease.Check(
                    NativeMethods.acacia_tween_preview_begin(
                        (IntPtr)bytes,
                        checked((uint)buffer.WrittenCount),
                        (IntPtr)(&leaseId)
                    )
                );
            return new(leaseId);
        }
        catch
        {
            if (leaseId == 0)
                foreach (ulong callback in callbacks)
                    TweenCallbackRegistry.Take(callback);
            throw;
        }
    }

    public void Seek(double positionSeconds)
    {
        ObjectDisposedException.ThrowIf(_restored, this);
        TweenSettings.RequireTime(positionSeconds, nameof(positionSeconds));
        _lease.Control(false, positionSeconds);
    }

    /// <summary>End preview and restore original values. Repeated calls are harmless.</summary>
    public void Restore()
    {
        if (_restored)
            return;
        _lease.Control(true, 0);
        _restored = true;
    }

    public void Dispose()
    {
        try
        {
            Restore();
        }
        finally
        {
            _lease.Dispose();
            _restored = true;
        }
    }

    private sealed class PreviewLease : NativeTweenHandle
    {
        internal PreviewLease(ulong id)
            : base(id) { }

        protected override bool ReleaseHandle() => NativeMethods.acacia_tween_preview_release(Id) == StatusCode.Ok;

        internal void Control(bool restore, double time)
        {
            bool retained = false;
            try
            {
                Acquire(out retained);
                TweenLease.Check(
                    restore
                        ? NativeMethods.acacia_tween_preview_restore(Id)
                        : NativeMethods.acacia_tween_preview_seek(Id, time)
                );
            }
            finally
            {
                if (retained)
                    DangerousRelease();
            }
        }
    }
}
