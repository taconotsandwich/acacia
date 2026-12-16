namespace Acacia.Engine.Tweening;

/// <summary>Reads and controls a playback by identity through the active world.</summary>
internal static class TweenNativePlayback
{
    internal static unsafe bool TryRead(TweenId id, out FfiTweenSnapshot snapshot)
    {
        snapshot = default;
        byte found = 0;
        fixed (FfiTweenSnapshot* output = &snapshot)
            TweenLease.Check(
                NativeMethods.acacia_tween_playback_snapshot(
                    id.Session,
                    id.Index,
                    id.Generation,
                    (IntPtr)output,
                    (IntPtr)(&found)
                )
            );
        return found != 0;
    }

    internal static void Control(TweenId id, byte operation, double value = 0) =>
        TweenLease.Check(
            NativeMethods.acacia_tween_playback_control(id.Session, id.Index, id.Generation, operation, value)
        );
}
