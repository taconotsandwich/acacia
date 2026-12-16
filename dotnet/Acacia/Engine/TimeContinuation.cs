namespace Acacia.Engine;

internal sealed class TimeContinuation : IContinuation
{
    private readonly float _duration;
    private float _elapsed;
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
                return _elapsed >= _duration;
            },
            ct: ct
        );
        return _pending;
    }

    public bool IsCompleted => _elapsed >= _duration;

    public void Register(Action continuation) => _pending?.Register(continuation);
}
