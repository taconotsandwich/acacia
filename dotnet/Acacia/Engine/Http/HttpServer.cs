#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_HTTP
using System.Collections.Concurrent;
using System.Collections.ObjectModel;
using System.Runtime.ExceptionServices;
using System.Text;

namespace Acacia.Engine.Http;

public enum HttpServerState : byte
{
    Stopped,
    Starting,
    Running,
    Stopping,
    Faulted,
}

public readonly record struct HttpServerBinding(string Host, ushort Port);

public sealed record HttpServerStatus(
    HttpServerState State,
    HttpServerBinding? Binding,
    bool Ready,
    ulong Generation,
    string? Error);

public sealed record HttpServerStats(
    ulong Generation,
    ulong AcceptedConnections,
    ulong ActiveConnections,
    ulong RejectedConnections,
    ulong ReceivedRequests,
    ulong AcceptedRequests,
    ulong CompletedRequests,
    ulong RejectedRequests,
    ulong TimedOutRequests,
    ulong AbortedRequests,
    ulong RequestBytes,
    ulong ResponseBytes,
    ulong ActiveRequests,
    ulong PendingRequests,
    ulong PendingBytes,
    ulong QueuedRequests,
    ulong PeakPendingRequests,
    ulong PeakPendingBytes)
{
    internal static readonly HttpServerStats Empty = new(
        0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0);
}

public sealed record HttpServerOptions
{
    public bool Required { get; init; } = true;
    public string Host { get; init; } = "127.0.0.1";
    public ushort Port { get; init; } = 8080;
    public int MaxRequestTargetBytes { get; init; } = 8 * 1024;
    public int MaxRequestHeaders { get; init; } = 64;
    public int MaxRequestHeaderBytes { get; init; } = 32 * 1024;
    public int MaxConcurrentRequests { get; init; } = 2048;
    public int MaxPendingRequests { get; init; } = 1024;
    public long MaxPendingBytes { get; init; } = 32L * 1024 * 1024;
    public int MaxConnections { get; init; } = 4096;
    public int MaxPendingWorldRequests { get; init; } = 256;
    public int MaxWorldRequestsPerPump { get; init; } = 64;
    public long MaxWorldWorkBytesPerPump { get; init; } = 4L * 1024 * 1024;
    public int MaxRequestBodyBytes { get; init; } = 1024 * 1024;
    public int MaxResponseHeaders { get; init; } = 64;
    public int MaxResponseHeaderBytes { get; init; } = 32 * 1024;
    public int MaxResponseBodyBytes { get; init; } = 4 * 1024 * 1024;
    public TimeSpan RequestTimeout { get; init; } = TimeSpan.FromSeconds(30);
    public TimeSpan ShutdownTimeout { get; init; } = TimeSpan.FromSeconds(5);
    public IServiceProvider? Services { get; init; }

    internal void Validate()
    {
        if (string.IsNullOrWhiteSpace(Host))
            throw new ArgumentException("HTTP server host must not be empty.", nameof(Host));
        if (MaxRequestTargetBytes <= 0)
            throw new ArgumentOutOfRangeException(nameof(MaxRequestTargetBytes));
        if (MaxRequestHeaders <= 0)
            throw new ArgumentOutOfRangeException(nameof(MaxRequestHeaders));
        if (MaxRequestHeaderBytes <= 0)
            throw new ArgumentOutOfRangeException(nameof(MaxRequestHeaderBytes));
        if (MaxConcurrentRequests <= 0)
            throw new ArgumentOutOfRangeException(nameof(MaxConcurrentRequests));
        if (MaxPendingRequests <= 0)
            throw new ArgumentOutOfRangeException(nameof(MaxPendingRequests));
        if (MaxPendingBytes <= 0)
            throw new ArgumentOutOfRangeException(nameof(MaxPendingBytes));
        if (MaxConnections <= 0)
            throw new ArgumentOutOfRangeException(nameof(MaxConnections));
        if (MaxPendingWorldRequests <= 0)
            throw new ArgumentOutOfRangeException(nameof(MaxPendingWorldRequests));
        if (MaxWorldRequestsPerPump <= 0)
            throw new ArgumentOutOfRangeException(nameof(MaxWorldRequestsPerPump));
        if (MaxWorldWorkBytesPerPump <= 0)
            throw new ArgumentOutOfRangeException(nameof(MaxWorldWorkBytesPerPump));
        if (MaxRequestBodyBytes <= 0)
            throw new ArgumentOutOfRangeException(nameof(MaxRequestBodyBytes));
        if (MaxResponseHeaders <= 0)
            throw new ArgumentOutOfRangeException(nameof(MaxResponseHeaders));
        if (MaxResponseHeaderBytes <= 0)
            throw new ArgumentOutOfRangeException(nameof(MaxResponseHeaderBytes));
        if (MaxResponseBodyBytes <= 0)
            throw new ArgumentOutOfRangeException(nameof(MaxResponseBodyBytes));
        if (RequestTimeout <= TimeSpan.Zero || RequestTimeout == Timeout.InfiniteTimeSpan)
            throw new ArgumentOutOfRangeException(nameof(RequestTimeout));
        if (ShutdownTimeout <= TimeSpan.Zero || ShutdownTimeout == Timeout.InfiniteTimeSpan)
            throw new ArgumentOutOfRangeException(nameof(ShutdownTimeout));
    }
}

public sealed partial class HttpServer : IDisposable, IAsyncDisposable
{
    private static readonly object s_playExitSync = new();
    private static readonly HashSet<HttpServer> s_playExitServers = new();

    private readonly object _sync = new();
    private readonly SemaphoreSlim _lifecycleGate = new(1, 1);
    private readonly Func<IHttpServerBackend> _backendFactory;
    private HttpRouteGroupDefinition _rootDefinition;
    private HttpRouteGroup _rootGroup;
    private readonly List<HttpRouteDefinition> _routes = new();
    private IHttpServerBackend? _backend;
    private HttpServerRun? _run;
    private HttpServerState _state;
    private HttpServerBinding? _binding;
    private HttpServerStats _stats = HttpServerStats.Empty;
    private bool _ready;
    private ulong _generation;
    private string? _error;
    private HttpServerLifetimeState _lifetimeState;
    private Task? _disposeTask;
    private int _routeEpoch;
    private bool _managedPlayClosing;

    public HttpServer()
        : this(HttpBackendProvider.Create)
    {
    }

    internal HttpServer(Func<IHttpServerBackend> backendFactory)
    {
        _backendFactory = backendFactory ?? throw new ArgumentNullException(nameof(backendFactory));
        _rootDefinition = new HttpRouteGroupDefinition("", null, _routeEpoch);
        _rootGroup = new HttpRouteGroup(this, _rootDefinition);
    }

    public HttpRouteGroup Routes => Volatile.Read(ref _rootGroup);

    public HttpServerStatus Status
    {
        get
        {
            lock (_sync)
                return new HttpServerStatus(_state, _binding, _ready, _generation, _error);
        }
    }

    public HttpServerStats Stats
    {
        get
        {
            lock (_sync)
            {
                if (_state == HttpServerState.Running && _backend is not null)
                    _stats = _backend.GetStats();
                return _stats;
            }
        }
    }

    public HttpServerState State
    {
        get
        {
            lock (_sync)
                return _state;
        }
    }

    public bool IsRunning => State == HttpServerState.Running;

    public bool IsReady
    {
        get
        {
            lock (_sync)
                return _ready;
        }
    }

    public HttpRouteGroup Group(string prefix) => Routes.Group(prefix);

    public HttpServer Use(HttpMiddleware middleware)
    {
        Routes.Use(middleware);
        return this;
    }

    public HttpRoute Map(
        string method,
        string pattern,
        Func<HttpContext, HttpResult> handler) =>
        Routes.Map(method, pattern, handler);

    public HttpRoute Map(
        string method,
        string pattern,
        Func<HttpContext, CancellationToken, ValueTask<HttpResult>> handler) =>
        Routes.Map(method, pattern, handler);

    public HttpRoute MapWorld(
        string method,
        string pattern,
        Func<HttpContext, HttpResult> handler) =>
        Routes.MapWorld(method, pattern, handler);

    public HttpRoute MapGet(string pattern, Func<HttpContext, HttpResult> handler) =>
        Routes.MapGet(pattern, handler);

    public HttpRoute MapGet(
        string pattern,
        Func<HttpContext, CancellationToken, ValueTask<HttpResult>> handler) =>
        Routes.MapGet(pattern, handler);

    public HttpRoute MapPost(string pattern, Func<HttpContext, HttpResult> handler) =>
        Routes.MapPost(pattern, handler);

    public HttpRoute MapPost(
        string pattern,
        Func<HttpContext, CancellationToken, ValueTask<HttpResult>> handler) =>
        Routes.MapPost(pattern, handler);

    public HttpRoute MapPut(string pattern, Func<HttpContext, HttpResult> handler) =>
        Routes.MapPut(pattern, handler);

    public HttpRoute MapPut(
        string pattern,
        Func<HttpContext, CancellationToken, ValueTask<HttpResult>> handler) =>
        Routes.MapPut(pattern, handler);

    public HttpRoute MapPatch(string pattern, Func<HttpContext, HttpResult> handler) =>
        Routes.MapPatch(pattern, handler);

    public HttpRoute MapPatch(
        string pattern,
        Func<HttpContext, CancellationToken, ValueTask<HttpResult>> handler) =>
        Routes.MapPatch(pattern, handler);

    public HttpRoute MapDelete(string pattern, Func<HttpContext, HttpResult> handler) =>
        Routes.MapDelete(pattern, handler);

    public HttpRoute MapDelete(
        string pattern,
        Func<HttpContext, CancellationToken, ValueTask<HttpResult>> handler) =>
        Routes.MapDelete(pattern, handler);

    public HttpRoute MapWorldGet(string pattern, Func<HttpContext, HttpResult> handler) =>
        Routes.MapWorldGet(pattern, handler);

    public HttpRoute MapWorldPost(string pattern, Func<HttpContext, HttpResult> handler) =>
        Routes.MapWorldPost(pattern, handler);

    public HttpRoute MapGet<TResponse>(string pattern, Func<HttpContext, TResponse> handler) =>
        Routes.MapGet(pattern, handler);

    public HttpRoute MapGet<TResponse>(
        string pattern,
        Func<HttpContext, CancellationToken, ValueTask<TResponse>> handler) =>
        Routes.MapGet(pattern, handler);

    public HttpRoute MapPost<TRequest, TResponse>(
        string pattern,
        Func<TRequest, HttpContext, TResponse> handler) =>
        Routes.MapPost(pattern, handler);

    public HttpRoute MapPost<TRequest, TResponse>(
        string pattern,
        Func<TRequest, HttpContext, CancellationToken, ValueTask<TResponse>> handler) =>
        Routes.MapPost(pattern, handler);

    public HttpRoute MapPost<TRequest>(
        string pattern,
        Func<TRequest, HttpContext, HttpResult> handler) =>
        Routes.MapPost(pattern, handler);

    public HttpRoute MapPost<TRequest>(
        string pattern,
        Func<TRequest, HttpContext, CancellationToken, ValueTask<HttpResult>> handler) =>
        Routes.MapPost(pattern, handler);

    public HttpRoute MapPut<TRequest, TResponse>(
        string pattern,
        Func<TRequest, HttpContext, TResponse> handler) =>
        Routes.MapPut(pattern, handler);

    public HttpRoute MapPut<TRequest, TResponse>(
        string pattern,
        Func<TRequest, HttpContext, CancellationToken, ValueTask<TResponse>> handler) =>
        Routes.MapPut(pattern, handler);

    public HttpRoute MapPatch<TRequest, TResponse>(
        string pattern,
        Func<TRequest, HttpContext, TResponse> handler) =>
        Routes.MapPatch(pattern, handler);

    public HttpRoute MapPatch<TRequest, TResponse>(
        string pattern,
        Func<TRequest, HttpContext, CancellationToken, ValueTask<TResponse>> handler) =>
        Routes.MapPatch(pattern, handler);

    public HttpRoute MapDelete<TResponse>(
        string pattern,
        Func<HttpContext, TResponse> handler) =>
        Routes.MapDelete(pattern, handler);

    public HttpRoute MapDelete<TResponse>(
        string pattern,
        Func<HttpContext, CancellationToken, ValueTask<TResponse>> handler) =>
        Routes.MapDelete(pattern, handler);

    public HttpRoute MapWorldGet<TResponse>(
        string pattern,
        Func<HttpContext, TResponse> handler) =>
        Routes.MapWorldGet(pattern, handler);

    public HttpRoute MapWorldPost<TRequest, TResponse>(
        string pattern,
        Func<TRequest, HttpContext, TResponse> handler) =>
        Routes.MapWorldPost(pattern, handler);

    public HttpRoute MapWorldPost<TRequest>(
        string pattern,
        Func<TRequest, HttpContext, HttpResult> handler) =>
        Routes.MapWorldPost(pattern, handler);

    public void Start(HttpServerOptions? options = null)
    {
        StartAsync(options).AsTask().GetAwaiter().GetResult();
    }

    public void Stop()
    {
        StopAsync().AsTask().GetAwaiter().GetResult();
    }

    public void SetReady(bool ready)
    {
        HttpHandlerExecutionScope.ThrowIfActive();
        lock (_sync)
        {
            ThrowIfDisposalStarted();
            ThrowIfManagedPlayClosing();
            if (_state != HttpServerState.Running || _backend is null)
                throw new InvalidOperationException("HTTP server readiness can only change while running.");
            _backend.SetReady(ready);
            _ready = ready;
        }
    }

    public async ValueTask StartAsync(
        HttpServerOptions? options = null,
        CancellationToken cancellationToken = default)
    {
#if ACACIA_BROWSER
        throw new PlatformNotSupportedException(
            "Browser builds cannot start an HTTP server. Deploy an acacia build --server binary for server HTTP routes.");
#else
        using IDisposable admission = ManagedServiceStartGate.Enter();
        HttpHandlerExecutionScope.ThrowIfActive();
        options ??= new HttpServerOptions();
        options.Validate();

        await _lifecycleGate.WaitAsync(cancellationToken).ConfigureAwait(false);
        try
        {
            ThrowIfDisposalStarted();
            List<HttpRouteDefinition> routes;
            lock (_sync)
            {
                if (_state is not HttpServerState.Stopped and not HttpServerState.Faulted)
                    throw new InvalidOperationException($"HTTP server cannot start while {_state}.");
                RegisterForPlayExit(this);
                routes = new List<HttpRouteDefinition>(_routes);
                _state = HttpServerState.Starting;
                _binding = null;
                _generation = 0;
                _stats = HttpServerStats.Empty;
                _ready = false;
                _error = null;
            }

            HttpServerRun? run = null;
            IHttpServerBackend? backend = null;
            try
            {
                backend = _backendFactory()
                    ?? throw new InvalidOperationException("HTTP backend factory returned null.");
                run = new HttpServerRun(routes, options);
                HttpBackendBinding binding = await backend.StartAsync(
                    options,
                    CreateBackendRoutes(routes),
                    run.DispatchAsync,
                    run.PumpWorldRequests,
                    cancellationToken).ConfigureAwait(false);

                lock (_sync)
                {
                    _backend = backend;
                    _run = run;
                    _binding = new HttpServerBinding(binding.Host, binding.Port);
                    _generation = binding.Generation;
                    _stats = HttpServerStats.Empty with { Generation = binding.Generation };
                    _ready = false;
                    _state = HttpServerState.Running;
                }
            }
            catch (Exception exception)
            {
                run?.Cancel();
                if (backend is not null)
                {
                    if (options.Required)
                    {
                        try
                        {
                            backend.ReportFatalStartupFailure(exception.Message);
                        }
                        catch
                        {
                        }
                    }
                    try
                    {
                        await backend.DisposeAsync().ConfigureAwait(false);
                    }
                    catch
                    {
                    }
                }
                lock (_sync)
                {
                    _state = HttpServerState.Faulted;
                    _error = exception.Message;
                    _backend = null;
                    _run = null;
                    _binding = null;
                    _ready = false;
                }
                throw;
            }
        }
        finally
        {
            _lifecycleGate.Release();
        }
#endif
    }

    public async ValueTask StopAsync(CancellationToken cancellationToken = default)
    {
        HttpHandlerExecutionScope.ThrowIfActive();
        lock (_sync)
        {
            if (_managedPlayClosing)
                return;
        }
        await _lifecycleGate.WaitAsync(cancellationToken).ConfigureAwait(false);
        try
        {
            lock (_sync)
            {
                if (_managedPlayClosing)
                    return;
            }
            ThrowIfDisposalStarted();
            await StopCoreAsync(cancellationToken).ConfigureAwait(false);
        }
        finally
        {
            _lifecycleGate.Release();
        }
    }

    public ValueTask DisposeAsync()
    {
        HttpHandlerExecutionScope.ThrowIfActive();
        TaskCompletionSource<object?> completion;
        Task disposeTask;
        lock (_sync)
        {
            if (_managedPlayClosing)
                return ValueTask.CompletedTask;
            if (_disposeTask is not null)
                return new ValueTask(_disposeTask);
            if (_lifetimeState == HttpServerLifetimeState.Disposed)
                return ValueTask.CompletedTask;

            _lifetimeState = HttpServerLifetimeState.DisposeRequested;
            completion = new TaskCompletionSource<object?>(
                TaskCreationOptions.RunContinuationsAsynchronously);
            _disposeTask = completion.Task;
            disposeTask = completion.Task;
        }

        _ = CompleteDisposeAsync(completion);
        return new ValueTask(disposeTask);
    }
}

internal enum HttpServerLifetimeState : byte
{
    Active,
    DisposeRequested,
    Disposed,
}
#endif
