namespace Acacia.Engine.Tweening;

internal sealed class TweenLease : NativeTweenHandle
{
    internal TweenLease(ulong id)
        : base(id) { }

    protected override bool ReleaseHandle() => NativeMethods.acacia_tween_lease_release(Id) == StatusCode.Ok;

    internal unsafe FfiTweenSnapshot Read()
    {
        bool retained = false;
        try
        {
            Acquire(out retained);
            FfiTweenSnapshot snapshot = default;
            Check(NativeMethods.acacia_tween_lease_snapshot(Id, (IntPtr)(&snapshot)));
            return snapshot;
        }
        finally
        {
            if (retained)
                DangerousRelease();
        }
    }

    internal void Control(byte operation)
    {
        bool retained = false;
        try
        {
            Acquire(out retained);
            Check(NativeMethods.acacia_tween_lease_control(Id, operation));
        }
        finally
        {
            if (retained)
                DangerousRelease();
        }
    }

    internal unsafe bool Observe(byte kind)
    {
        bool retained = false;
        try
        {
            Acquire(out retained);
            byte applied = 0;
            Check(NativeMethods.acacia_tween_lease_observe(Id, kind, (IntPtr)(&applied)));
            return applied != 0;
        }
        finally
        {
            if (retained)
                DangerousRelease();
        }
    }

    internal void ObserveRetirement(IntPtr callback, IntPtr context)
    {
        bool retained = false;
        try
        {
            Acquire(out retained);
            Check(NativeMethods.acacia_tween_lease_wait(Id, callback, context));
        }
        finally
        {
            if (retained)
                DangerousRelease();
        }
    }

    internal static void Check(StatusCode status)
    {
        if (CaptureError(status) is { } error)
            throw error;
    }

    internal static Exception? CaptureError(StatusCode status)
    {
        if (status == StatusCode.Ok)
            return null;
        byte error = NativeMethods.acacia_tween_last_error();
        string message = NativeErrors.Describe("Tween playback operation failed", status);
        return error <= (byte)TweenError.InitializationMismatch
            ? new TweenException((TweenError)error, $"{(TweenError)error}: {message}")
            : new InvalidOperationException(message);
    }
}
