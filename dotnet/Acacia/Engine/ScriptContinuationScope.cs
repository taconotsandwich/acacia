namespace Acacia.Engine;

internal static class ScriptContinuationScope
{
    private static readonly AsyncLocal<CancellationToken> Current = new();

    internal static CancellationToken Token => Current.Value;

    internal static IDisposable Enter(CancellationToken token)
    {
        CancellationToken previous = Current.Value;
        Current.Value = token;
        return new Scope(previous);
    }

    private sealed class Scope(CancellationToken previous) : IDisposable
    {
        private bool _disposed;
        public void Dispose()
        {
            if (_disposed) return;
            Current.Value = previous;
            _disposed = true;
        }
    }
}

public static partial class ScriptBridge
{
    // ExecutionContext carries this ownership through async methods. Registering
    // an engine awaiter captures the scope token without changing its scheduler.
    public static IDisposable BeginContinuationScope(CancellationToken cancellationToken) =>
        ScriptContinuationScope.Enter(cancellationToken);
}
