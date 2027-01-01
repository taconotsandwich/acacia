namespace Acacia.Engine;

internal sealed class TimeContinuation : IContinuation
{
    private readonly float _duration;
    private float _elapsed;
    private bool _completed;
    private PendingContinuation? _pending;

    public TimeContinuation(float duration)
    {
        duration = RuntimeReferenceGuards.RequireNonNegative(duration, nameof(duration));
        _duration = duration;
        _elapsed = 0f;
    }

    internal PendingContinuation CreatePending(CancellationToken ct)
    {
        _pending = new PendingContinuation(
            () =>
            {
                _elapsed += Time.DeltaTime;
                _completed = _elapsed >= _duration;
                return _completed;
            },
            ct: ct
        );
        return _pending;
    }

    // Only a tick completes the wait, so a wait of 0 seconds ends in the next frame.
    public bool IsCompleted => _completed;

    public void Register(Action continuation) => _pending?.Register(continuation);
}
