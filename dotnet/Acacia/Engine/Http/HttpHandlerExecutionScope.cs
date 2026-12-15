#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_HTTP_SERVER

namespace Acacia.Engine.Http;

internal sealed class HttpHandlerExecutionScope : IDisposable
{
    private static readonly AsyncLocal<State?> s_current = new();

    private readonly State? _parent;
    private State? _state;

    private HttpHandlerExecutionScope(State state, State? parent)
    {
        _state = state;
        _parent = parent;
    }

    internal static HttpHandlerExecutionScope Enter()
    {
        State? parent = s_current.Value;
        var state = new State();
        s_current.Value = state;
        return new HttpHandlerExecutionScope(state, parent);
    }

    internal static void ThrowIfActive()
    {
        State? state = s_current.Value;
        if (state is not null && Volatile.Read(ref state.Active) != 0)
        {
            throw new InvalidOperationException(
                "HTTP server lifecycle cannot be changed from inside an HTTP handler.");
        }
    }

    public void Dispose()
    {
        State? state = Interlocked.Exchange(ref _state, null);
        if (state is null)
            return;
        Volatile.Write(ref state.Active, 0);
        if (ReferenceEquals(s_current.Value, state))
            s_current.Value = _parent;
    }

    private sealed class State
    {
        internal int Active = 1;
    }
}
#endif
