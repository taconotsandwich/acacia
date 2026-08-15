#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_HTTP
using System.Collections.Concurrent;
using System.Collections.ObjectModel;
using System.Runtime.ExceptionServices;
using System.Text;

namespace Acacia.Engine.Http;

internal sealed class HttpWorldRequestQueue
{
    private readonly object _sync = new();
    private readonly int _capacity;
    private readonly LinkedList<HttpPendingWorldRequest> _pending = new();
    private HttpResult _closedResult = HttpResults.ServiceUnavailable();
    private bool _closed;

    internal HttpWorldRequestQueue(int capacity)
    {
        _capacity = capacity;
    }

    internal ValueTask<HttpResult> Enqueue(
        HttpContext context,
        WorldHttpHandler handler,
        CancellationToken cancellationToken)
    {
        var pending = new HttpPendingWorldRequest(context, handler);
        lock (_sync)
        {
            if (_closed)
                return ValueTask.FromResult(_closedResult);
            if (cancellationToken.IsCancellationRequested)
                return ValueTask.FromResult(HttpResults.Status(504));
            if (_pending.Count >= _capacity)
                return ValueTask.FromResult(HttpResults.TooManyRequests());
            pending.Node = _pending.AddLast(pending);
        }

        pending.Cancellation = cancellationToken.Register(
            static state =>
            {
                var entry = ((HttpWorldRequestQueue Queue, HttpPendingWorldRequest Pending))state!;
                entry.Queue.Cancel(entry.Pending, HttpResults.Status(504));
            },
            (this, pending));
        return new ValueTask<HttpResult>(pending.Completion.Task);
    }

    internal int Pump(int maxRequests, long maxBytes)
    {
        int handled = 0;
        long workBytes = 0;
        while (handled < maxRequests)
        {
            HttpPendingWorldRequest? pending;
            lock (_sync)
            {
                LinkedListNode<HttpPendingWorldRequest>? node = _pending.First;
                if (node is null)
                    break;
                long requestBytes = node.Value.Context.Request.Body.Length;
                if (requestBytes > maxBytes - workBytes)
                    break;
                _pending.Remove(node);
                pending = node.Value;
                pending.Node = null;
            }

            pending.Cancellation.Dispose();
            workBytes = checked(workBytes + pending.Context.Request.Body.Length);
            if (!pending.Completion.Task.IsCompleted)
            {
                try
                {
                    using HttpHandlerExecutionScope scope = HttpHandlerExecutionScope.Enter();
                    HttpResult result = pending.Handler(pending.Context)
                        ?? HttpResults.InternalServerError();
                    workBytes = checked(workBytes + result.Body.Length);
                    pending.Completion.TrySetResult(result);
                }
                catch (Exception exception) when (ScriptBridge.IsDispatchFatal(exception))
                {
                    pending.Completion.TrySetResult(HttpResults.InternalServerError());
                    throw;
                }
                catch (Exception exception) when (!ScriptBridge.IsDispatchFatal(exception))
                {
                    pending.Completion.TrySetResult(HttpResults.InternalServerError());
                }
            }
            handled++;
            if (workBytes >= maxBytes)
                break;
        }
        return handled;
    }

    internal void CancelAll(HttpResult result)
    {
        HttpPendingWorldRequest[] pending;
        lock (_sync)
        {
            _closed = true;
            _closedResult = result;
            pending = _pending.ToArray();
            _pending.Clear();
            foreach (HttpPendingWorldRequest request in pending)
                request.Node = null;
        }

        foreach (HttpPendingWorldRequest request in pending)
        {
            request.Cancellation.Dispose();
            request.Completion.TrySetResult(result);
        }
    }

    private void Cancel(HttpPendingWorldRequest pending, HttpResult result)
    {
        lock (_sync)
        {
            if (pending.Node is not null)
            {
                _pending.Remove(pending.Node);
                pending.Node = null;
            }
        }
        pending.Completion.TrySetResult(result);
    }
}

internal sealed class HttpPendingWorldRequest
{
    internal HttpPendingWorldRequest(HttpContext context, WorldHttpHandler handler)
    {
        Context = context;
        Handler = handler;
        Completion = new TaskCompletionSource<HttpResult>(TaskCreationOptions.RunContinuationsAsynchronously);
    }

    internal HttpContext Context { get; }
    internal WorldHttpHandler Handler { get; }
    internal TaskCompletionSource<HttpResult> Completion { get; }
    internal LinkedListNode<HttpPendingWorldRequest>? Node { get; set; }
    internal CancellationTokenRegistration Cancellation { get; set; }
}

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

internal sealed record HttpBackendRequest(
    string Method,
    HttpBackendExecution Execution,
    string Path,
    string QueryString,
    IReadOnlyDictionary<string, IReadOnlyList<string>> Headers,
    ReadOnlyMemory<byte> Body,
    string? RemoteAddress = null,
    ulong RemainingTimeoutMilliseconds = ulong.MaxValue)
{
    internal static HttpBackendRequest Create(
        string method,
        string path,
        ReadOnlyMemory<byte> body = default,
        string queryString = "",
        IReadOnlyDictionary<string, IReadOnlyList<string>>? headers = null,
        string? remoteAddress = null,
        HttpBackendExecution execution = HttpBackendExecution.Service,
        ulong remainingTimeoutMilliseconds = ulong.MaxValue)
    {
        return new HttpBackendRequest(
            method,
            execution,
            path,
            queryString,
            headers ?? EmptyHeaders,
            body,
            remoteAddress,
            remainingTimeoutMilliseconds);
    }

    private static readonly IReadOnlyDictionary<string, IReadOnlyList<string>> EmptyHeaders =
        new ReadOnlyDictionary<string, IReadOnlyList<string>>(
            new Dictionary<string, IReadOnlyList<string>>());
}

internal readonly record struct HttpBackendResponse(
    int StatusCode,
    ReadOnlyMemory<byte> Body,
    IReadOnlyDictionary<string, IReadOnlyList<string>> Headers)
{
    internal static HttpBackendResponse FromResult(HttpResult result)
    {
        return new HttpBackendResponse(result.StatusCode, result.Body, result.Headers);
    }
}

internal readonly record struct HttpBackendBinding(string Host, ushort Port, ulong Generation);

internal enum HttpBackendExecution : byte
{
    Service,
    World,
}

internal readonly record struct HttpBackendRoute(
    string Method,
    string Pattern,
    HttpBackendExecution Execution);

internal delegate ValueTask<HttpBackendResponse> HttpBackendDispatcher(
    HttpBackendRequest request,
    CancellationToken cancellationToken);

internal delegate int HttpWorldPump();

internal interface IHttpServerBackend : IAsyncDisposable
{
    ValueTask<HttpBackendBinding> StartAsync(
        HttpServerOptions options,
        IReadOnlyList<HttpBackendRoute> routes,
        HttpBackendDispatcher dispatcher,
        HttpWorldPump worldPump,
        CancellationToken cancellationToken);

    ValueTask StopAsync(CancellationToken cancellationToken);

    bool QuiesceForPlayExit();

    bool AbandonAfterNativeStop();

    void SetReady(bool ready);

    HttpServerStats GetStats();

    void ReportFatalStartupFailure(string message);
}

internal static class HttpBackendProvider
{
    private static readonly object s_sync = new();
    private static Func<IHttpServerBackend>? s_factory;
    private static bool s_nativeInstalled;

    internal static void InstallNative()
    {
        lock (s_sync)
        {
            if (s_nativeInstalled)
                return;
            if (s_factory is not null)
                throw new InvalidOperationException("An HTTP server backend is already installed.");
            s_factory = static () => new NativeHttpServerBackend();
            s_nativeInstalled = true;
        }
    }

    internal static IHttpServerBackend Create()
    {
        Func<IHttpServerBackend>? factory;
        lock (s_sync)
            factory = s_factory;
        return factory is null ? new MissingHttpServerBackend() : factory();
    }
}

internal sealed class MissingHttpServerBackend : IHttpServerBackend
{
    public ValueTask<HttpBackendBinding> StartAsync(
        HttpServerOptions options,
        IReadOnlyList<HttpBackendRoute> routes,
        HttpBackendDispatcher dispatcher,
        HttpWorldPump worldPump,
        CancellationToken cancellationToken)
    {
        _ = options;
        _ = routes;
        _ = dispatcher;
        _ = worldPump;
        _ = cancellationToken;
        throw new PlatformNotSupportedException(
            "ServerHttp requires an `acacia build --server` binary with the acacia-http package.");
    }

    public ValueTask StopAsync(CancellationToken cancellationToken)
    {
        _ = cancellationToken;
        return ValueTask.CompletedTask;
    }

    public bool AbandonAfterNativeStop() => true;

    public bool QuiesceForPlayExit() => true;

    public void SetReady(bool ready)
    {
        _ = ready;
        throw new PlatformNotSupportedException(
            "ServerHttp requires an `acacia build --server` binary with the acacia-http package.");
    }

    public HttpServerStats GetStats() => HttpServerStats.Empty;

    public void ReportFatalStartupFailure(string message)
    {
        _ = message;
    }

    public ValueTask DisposeAsync() => ValueTask.CompletedTask;
}
#endif
