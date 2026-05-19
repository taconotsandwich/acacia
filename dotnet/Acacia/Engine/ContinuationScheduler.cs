using System.Threading;

namespace Acacia.Engine;

/// <summary>
/// Manages pending async continuations. Ticked once per frame from ScriptBridge
/// to evaluate predicates and resume waiting coroutines.
/// </summary>
internal static class ContinuationScheduler
{
    private static readonly List<PendingContinuation> Pending = new();
    private static readonly List<PendingContinuation> ToAdd = new();
    private static bool _ticking;

    internal static void Add(PendingContinuation cont)
    {
        if (_ticking)
            ToAdd.Add(cont);
        else
            Pending.Add(cont);
    }

    internal static void Tick()
    {
        _ticking = true;
        for (int i = Pending.Count - 1; i >= 0; i--)
        {
            var cont = Pending[i];
            // Skip and discard continuations whose cancellation token fired.
            if (cont.CancellationToken.IsCancellationRequested)
            {
                Pending.RemoveAt(i);
                continue;
            }
            if (cont.IsReady())
            {
                Pending.RemoveAt(i);
                cont.Invoke();
            }
        }
        _ticking = false;

        if (ToAdd.Count > 0)
        {
            Pending.AddRange(ToAdd);
            ToAdd.Clear();
        }
    }

    /// <summary>
    /// Remove all pending continuations associated with the given entity.
    /// Called when an entity is destroyed to prevent use-after-destroy bugs.
    /// </summary>
    internal static void PurgeEntity(ulong entityBits)
    {
        Pending.RemoveAll(c => c.EntityBits == entityBits);
        ToAdd.RemoveAll(c => c.EntityBits == entityBits);
    }

    internal static void Clear()
    {
        Pending.Clear();
        ToAdd.Clear();
    }
}

internal sealed class PendingContinuation
{
    private readonly Func<bool> _predicate;
    private Action? _callback;

    /// <summary>Entity this continuation is bound to (0 = unbound).</summary>
    public ulong EntityBits { get; }

    /// <summary>Cancellation token for early termination.</summary>
    public CancellationToken CancellationToken { get; }

    public PendingContinuation(Func<bool> predicate, ulong entityBits = 0,
        CancellationToken ct = default)
    {
        _predicate = predicate;
        EntityBits = entityBits;
        CancellationToken = ct;
    }

    public bool IsReady() => _predicate();

    public void Register(Action callback) => _callback = callback;

    public void Invoke() => _callback?.Invoke();
}
