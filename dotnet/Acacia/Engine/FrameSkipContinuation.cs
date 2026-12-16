namespace Acacia.Engine;

internal sealed class FrameSkipContinuation : IContinuation
{
    private int _remaining;
    private PendingContinuation? _pending;

    public FrameSkipContinuation(int frames)
    {
        if (frames < 0)
            throw new ArgumentOutOfRangeException(nameof(frames), frames, "Frame count must be non-negative.");
        _remaining = frames;
    }

    internal PendingContinuation CreatePending(CancellationToken ct)
    {
        _pending = new PendingContinuation(
            () =>
            {
                _remaining--;
                return _remaining <= 0;
            },
            ct: ct
        );
        return _pending;
    }

    public bool IsCompleted => _remaining <= 0;

    public void Register(Action continuation) => _pending?.Register(continuation);
}
