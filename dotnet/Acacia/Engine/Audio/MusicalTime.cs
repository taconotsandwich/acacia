namespace Acacia.Engine.Audio;

/// <summary>
/// A retained position on the musical clock. It follows tempo changes until
/// the first start or stop that uses it is rendered; meter and tick changes do
/// not move it. Get one from <see cref="AudioClock.ScheduleBeat"/> or
/// <see cref="AudioClock.ScheduleQuantized"/>.
/// </summary>
/// <remarks>
/// A start or stop that took the position keeps its own reference. The engine
/// holds 4096 positions: dispose one that is no longer needed when many are
/// made, or leave it to the garbage collector.
/// </remarks>
public sealed class MusicalTime : IDisposable
{
    private readonly ulong _handle;
    private int _disposed;

    internal MusicalTime(ulong handle) => _handle = handle;

    ~MusicalTime() => Release();

    internal ulong Handle
    {
        get
        {
            ObjectDisposedException.ThrowIf(Volatile.Read(ref _disposed) != 0, this);
            return _handle;
        }
    }

    public void Dispose()
    {
        Release();
        GC.SuppressFinalize(this);
    }

    private void Release()
    {
        if (Interlocked.Exchange(ref _disposed, 1) != 0)
            return;
        // Nobody reads why a release failed, so the reason must not wait for the next failure of this thread.
        if (NativeMethods.acacia_audio_schedule_release(_handle) != StatusCode.Ok)
            _ = NativeErrors.TakeLastError();
    }
}
