namespace Acacia.Engine;

/// <summary>A wait that ends the next time the engine reaches a phase.</summary>
internal sealed class PhaseSignalContinuation : IContinuation
{
    private readonly Phase _targetPhase;
    private PendingContinuation? _pending;

    internal PhaseSignalContinuation(Phase targetPhase)
    {
        EnumGuards.ThrowIfUndefined(targetPhase, nameof(targetPhase));
        _targetPhase = targetPhase;
    }

    internal PendingContinuation CreatePending(CancellationToken ct)
    {
        _pending = new PendingContinuation(() => IsCompleted = true, ct: ct, phase: _targetPhase);
        return _pending;
    }

    public bool IsCompleted { get; private set; }

    public void Register(Action continuation) => _pending?.Register(continuation);
}
