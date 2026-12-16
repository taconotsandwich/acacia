namespace Acacia.Engine;

internal sealed class PhaseSignalContinuation : IContinuation
{
    private readonly Phase _targetPhase;
    private bool _armed;
    private PendingContinuation? _pending;

    internal PhaseSignalContinuation(Phase targetPhase)
    {
        EnumGuards.ThrowIfUndefined(targetPhase, nameof(targetPhase));
        _targetPhase = targetPhase;
        _armed = false;
    }

    internal PendingContinuation CreatePending(CancellationToken ct)
    {
        _pending = new PendingContinuation(
            () =>
            {
                if (!_armed)
                {
                    _armed = true;
                    return false;
                }
                return Acacia.CurrentPhase == _targetPhase;
            },
            ct: ct
        );
        return _pending;
    }

    public bool IsCompleted => _armed && Acacia.CurrentPhase == _targetPhase;

    public void Register(Action continuation) => _pending?.Register(continuation);
}
