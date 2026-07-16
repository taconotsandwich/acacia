#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_HTTP
using System.Collections.Concurrent;
using System.Collections.ObjectModel;
using System.Runtime.ExceptionServices;
using System.Text;

namespace Acacia.Engine;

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

public sealed class HttpServer : IDisposable, IAsyncDisposable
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

    public void Dispose()
    {
        DisposeAsync().AsTask().GetAwaiter().GetResult();
    }

    internal void MutateRoutes(int routeEpoch, Action mutation)
    {
        using IDisposable admission = ManagedServiceStartGate.Enter();
        ArgumentNullException.ThrowIfNull(mutation);
        lock (_sync)
        {
            ThrowIfDisposalStarted();
            if (_state is not HttpServerState.Stopped and not HttpServerState.Faulted)
                throw new InvalidOperationException("HTTP routes can only be changed while the server is stopped.");
            if (routeEpoch != _routeEpoch)
                throw new InvalidOperationException("The HTTP route handle belongs to a retired gameplay scope.");
            RegisterForPlayExit(this);
            mutation();
        }
    }

    internal void AddRoute(HttpRouteDefinition route)
    {
        _routes.Add(route);
    }

    internal int PumpWorldRequests()
    {
        HttpServerRun? run;
        lock (_sync)
            run = _state == HttpServerState.Running ? _run : null;
        return run?.PumpWorldRequests() ?? 0;
    }

    internal int PumpWorldRequests(int maxRequests)
    {
        if (maxRequests <= 0)
            throw new ArgumentOutOfRangeException(nameof(maxRequests));
        HttpServerRun? run;
        lock (_sync)
            run = _state == HttpServerState.Running ? _run : null;
        return run?.PumpWorldRequests(maxRequests) ?? 0;
    }

    internal async ValueTask StopAndResetGameplayRoutesAsync()
    {
        HttpHandlerExecutionScope.ThrowIfActive();
        await _lifecycleGate.WaitAsync().ConfigureAwait(false);
        try
        {
            ThrowIfDisposalStarted();
            await StopCoreAsync(CancellationToken.None).ConfigureAwait(false);
            lock (_sync)
            {
                checked
                {
                    _routeEpoch++;
                }
                _routes.Clear();
                _rootDefinition = new HttpRouteGroupDefinition("", null, _routeEpoch);
                Volatile.Write(ref _rootGroup, new HttpRouteGroup(this, _rootDefinition));
                UnregisterForPlayExit(this);
            }
        }
        finally
        {
            _lifecycleGate.Release();
        }
    }

    internal bool ResetForPlayExit()
    {
        if (!_lifecycleGate.Wait(0))
            return false;

        try
        {
            IHttpServerBackend? backend;
            HttpServerRun? run;
            int nextRouteEpoch;
            lock (_sync)
            {
                if (_lifetimeState == HttpServerLifetimeState.DisposeRequested)
                    return false;
                backend = _backend;
                run = _run;
                nextRouteEpoch = checked(_routeEpoch + 1);
                _state = HttpServerState.Stopping;
                _ready = false;
            }

            bool runAbandoned = run?.AbandonForPlayExit() ?? true;
            bool backendAbandoned = backend?.AbandonAfterNativeStop() ?? true;
            if (!runAbandoned || !backendAbandoned)
                return false;

            lock (_sync)
            {
                _backend = null;
                _run = null;
                _binding = null;
                _stats = HttpServerStats.Empty;
                _ready = false;
                _generation = 0;
                _error = null;
                _state = HttpServerState.Stopped;
                _managedPlayClosing = false;
                _routeEpoch = nextRouteEpoch;
                _routes.Clear();
                _rootDefinition = new HttpRouteGroupDefinition("", null, _routeEpoch);
                Volatile.Write(ref _rootGroup, new HttpRouteGroup(this, _rootDefinition));
                UnregisterForPlayExit(this);
            }
            return true;
        }
        finally
        {
            _lifecycleGate.Release();
        }
    }

    internal bool QuiesceForPlayExit()
    {
        if (!_lifecycleGate.Wait(0))
            return false;
        IHttpServerBackend? backend;
        HttpServerRun? run;
        try
        {
            lock (_sync)
            {
                if (_lifetimeState == HttpServerLifetimeState.DisposeRequested)
                    return false;
                backend = _backend;
                run = _run;
                _managedPlayClosing = true;
                _ready = false;
                if (_state != HttpServerState.Stopped)
                    _state = HttpServerState.Stopping;
            }
        }
        finally
        {
            _lifecycleGate.Release();
        }

        bool succeeded = true;
        try
        {
            run?.Cancel();
        }
        catch
        {
            succeeded = false;
        }
        try
        {
#if ACACIA_BROWSER
            succeeded &= run?.IsQuiesced ?? true;
#else
            run?.WaitForWorkersAsync(CancellationToken.None)
                .AsTask()
                .GetAwaiter()
                .GetResult();
#endif
        }
        catch
        {
            succeeded = false;
        }
        try
        {
            succeeded &= run?.IsQuiesced ?? true;
            succeeded &= backend?.QuiesceForPlayExit() ?? true;
        }
        catch
        {
            succeeded = false;
        }
        return succeeded;
    }

    private async Task StopCoreAsync(CancellationToken cancellationToken)
    {
        IHttpServerBackend? backend;
        HttpServerRun? run;
        lock (_sync)
        {
            if (_state == HttpServerState.Stopped)
                return;

            _state = HttpServerState.Stopping;
            backend = _backend;
            run = _run;
            if (backend is not null)
            {
                try
                {
                    _stats = backend.GetStats();
                }
                catch
                {
                }
            }
            _ready = false;
        }

        run?.Cancel();
        Exception? failure = null;
        bool backendStopped = backend is null;
        bool backendDisposed = backend is null;
        HttpServerStats? finalStats = null;

        if (backend is not null)
        {
            try
            {
                await backend.StopAsync(cancellationToken).ConfigureAwait(false);
                backendStopped = true;
                finalStats = backend.GetStats();
            }
            catch (Exception exception)
            {
                failure = exception;
            }

            if (backendStopped)
            {
                try
                {
                    await backend.DisposeAsync().ConfigureAwait(false);
                    backendDisposed = true;
                }
                catch (Exception exception) when (failure is not null)
                {
                    _ = exception;
                }
                catch (Exception exception)
                {
                    failure = exception;
                }
            }
        }

        if (run is not null)
        {
            try
            {
                await run.WaitForWorkersAsync(cancellationToken).ConfigureAwait(false);
            }
            catch (Exception exception) when (failure is not null)
            {
                _ = exception;
            }
            catch (Exception exception)
            {
                failure = exception;
            }
        }

        bool workersRemain = run?.HasWorkers ?? false;
        bool retainBackend = !backendStopped || !backendDisposed;
        lock (_sync)
        {
            if (finalStats is not null)
                _stats = finalStats;
            _backend = retainBackend ? backend : null;
            _run = workersRemain ? run : null;
            if (!retainBackend)
                _binding = null;
            _ready = false;
            _state = retainBackend || workersRemain
                ? HttpServerState.Stopping
                : failure is null
                    ? HttpServerState.Stopped
                    : HttpServerState.Faulted;
            _error = failure?.Message;
        }

        if (failure is not null)
            ExceptionDispatchInfo.Capture(failure).Throw();
    }

    private async Task CompleteDisposeAsync(TaskCompletionSource<object?> completion)
    {
        try
        {
            await _lifecycleGate.WaitAsync().ConfigureAwait(false);
            try
            {
                await StopCoreAsync(CancellationToken.None).ConfigureAwait(false);
                lock (_sync)
                {
                    int nextRouteEpoch = checked(_routeEpoch + 1);
                    var rootDefinition = new HttpRouteGroupDefinition("", null, nextRouteEpoch);
                    var rootGroup = new HttpRouteGroup(this, rootDefinition);
                    _routeEpoch = nextRouteEpoch;
                    _routes.Clear();
                    _rootDefinition = rootDefinition;
                    Volatile.Write(ref _rootGroup, rootGroup);
                    UnregisterForPlayExit(this);
                    _lifetimeState = HttpServerLifetimeState.Disposed;
                }
            }
            finally
            {
                _lifecycleGate.Release();
            }
            completion.TrySetResult(null);
        }
        catch (Exception exception)
        {
            lock (_sync)
            {
                if (_lifetimeState != HttpServerLifetimeState.Disposed)
                {
                    _lifetimeState = HttpServerLifetimeState.Active;
                    _disposeTask = null;
                }
            }
            completion.TrySetException(exception);
        }
    }

    private void ThrowIfDisposalStarted()
    {
        lock (_sync)
        {
            ObjectDisposedException.ThrowIf(
                _lifetimeState != HttpServerLifetimeState.Active,
                this);
        }
    }

    private void ThrowIfManagedPlayClosing()
    {
        if (_managedPlayClosing)
        {
            throw new InvalidOperationException(
                "HTTP server operations are unavailable during managed play shutdown.");
        }
    }

    internal static bool ResetAllForPlayExit()
    {
        HttpServer[] servers;
        lock (s_playExitSync)
            servers = s_playExitServers.ToArray();

        bool succeeded = true;
        foreach (HttpServer server in servers)
        {
            try
            {
                succeeded &= server.ResetForPlayExit();
            }
            catch (Exception exception)
            {
                succeeded = false;
                try
                {
                    Console.Error.WriteLine(
                        $"[Acacia.Http] Administrative server reset failed: {exception}");
                }
                catch
                {
                }
            }
        }

        lock (s_playExitSync)
            return succeeded && s_playExitServers.Count == 0;
    }

    internal static bool QuiesceAllForPlayExit()
    {
        HttpServer[] servers;
        lock (s_playExitSync)
            servers = s_playExitServers.ToArray();
        bool succeeded = true;
        foreach (HttpServer server in servers)
        {
            try
            {
                succeeded &= server.QuiesceForPlayExit();
            }
            catch
            {
                succeeded = false;
            }
        }
        return succeeded;
    }

    internal static bool CanBeginPlayGeneration
    {
        get
        {
            lock (s_playExitSync)
                return s_playExitServers.Count == 0;
        }
    }

    internal static bool IsTrackedForPlayExitForTests(HttpServer server)
    {
        lock (s_playExitSync)
            return s_playExitServers.Contains(server);
    }

    private static void RegisterForPlayExit(HttpServer server)
    {
        lock (s_playExitSync)
            s_playExitServers.Add(server);
    }

    private static void UnregisterForPlayExit(HttpServer server)
    {
        lock (s_playExitSync)
            s_playExitServers.Remove(server);
    }

    private static IReadOnlyList<HttpBackendRoute> CreateBackendRoutes(
        IReadOnlyList<HttpRouteDefinition> routes)
    {
        var result = new HttpBackendRoute[routes.Count];
        for (int index = 0; index < routes.Count; index++)
        {
            HttpRouteDefinition route = routes[index];
            result[index] = new HttpBackendRoute(
                route.Method,
                route.Pattern.Template,
                route.WorldHandler is null
                    ? HttpBackendExecution.Service
                    : HttpBackendExecution.World);
        }
        return Array.AsReadOnly(result);
    }
}

internal enum HttpServerLifetimeState : byte
{
    Active,
    DisposeRequested,
    Disposed,
}

internal sealed class HttpServerRun
{
    private readonly HttpServerOptions _options;
    private readonly HttpRouter _router;
    private readonly HttpWorldRequestQueue _worldRequests;
    private readonly CancellationTokenSource _lifetime = new();
    private readonly SemaphoreSlim _concurrency;
    private readonly ConcurrentDictionary<long, Task> _workers = new();
    private long _nextWorkerId;
    private readonly IServiceProvider _services;
    private int _acceptingDispatches = 1;
    private int _activeDispatches;
    private int _abandoned;

    internal HttpServerRun(IReadOnlyList<HttpRouteDefinition> routes, HttpServerOptions options)
    {
        _options = options;
        _worldRequests = new HttpWorldRequestQueue(options.MaxPendingWorldRequests);
        _concurrency = new SemaphoreSlim(options.MaxConcurrentRequests, options.MaxConcurrentRequests);
        _services = options.Services ?? EmptyHttpServiceProvider.Instance;
        _router = new HttpRouter(routes, EnqueueWorldAsync);
    }

    internal ValueTask<HttpBackendResponse> DispatchAsync(
        HttpBackendRequest request,
        CancellationToken cancellationToken)
    {
        if (!TryEnterDispatch())
        {
            return ValueTask.FromResult(
                HttpBackendResponse.FromResult(HttpResults.ServiceUnavailable()));
        }
        return DispatchCoreAsync(request, cancellationToken);
    }

    private async ValueTask<HttpBackendResponse> DispatchCoreAsync(
        HttpBackendRequest request,
        CancellationToken cancellationToken)
    {
        try
        {
            if (_lifetime.IsCancellationRequested)
                return HttpBackendResponse.FromResult(HttpResults.ServiceUnavailable());
            TimeSpan requestTimeout = GetRequestTimeout(request.RemainingTimeoutMilliseconds);
            if (requestTimeout == TimeSpan.Zero)
                return HttpBackendResponse.FromResult(HttpResults.Status(504));
            int? requestRejection = ValidateRequest(request);
            if (requestRejection is not null)
                return HttpBackendResponse.FromResult(HttpResults.Status(requestRejection.Value));

            string method;
            try
            {
                method = HttpRoutePattern.NormalizeMethod(request.Method);
            }
            catch (ArgumentException)
            {
                return HttpBackendResponse.FromResult(HttpResults.BadRequest());
            }

            HttpRouteEndpoint? endpoint;
            IReadOnlyDictionary<string, string> routeValues;
            try
            {
                if (!_router.TryMatch(method, request.Path, out endpoint, out routeValues)
                    || endpoint is null)
                {
                    IReadOnlyList<string> allowed = _router.AllowedMethods(request.Path);
                    HttpResult missing = allowed.Count == 0
                        ? HttpResults.NotFound()
                        : HttpResults.Status(405).WithHeader("Allow", string.Join(", ", allowed));
                    return HttpBackendResponse.FromResult(missing);
                }
            }
            catch (ArgumentException)
            {
                return HttpBackendResponse.FromResult(HttpResults.BadRequest());
            }

            bool usesWorld = endpoint.Definition.WorldHandler is not null;
            if (usesWorld && request.Body.Length > _options.MaxWorldWorkBytesPerPump)
                return HttpBackendResponse.FromResult(HttpResults.Status(413));

            if (!_concurrency.Wait(0))
                return HttpBackendResponse.FromResult(HttpResults.TooManyRequests());

            using CancellationTokenSource requestLifetime = CancellationTokenSource.CreateLinkedTokenSource(
                cancellationToken,
                _lifetime.Token);
            bool workerOwnsConcurrency = false;
            try
            {
                requestLifetime.CancelAfter(requestTimeout);
                HttpContext context;
                try
                {
                    context = new HttpContext(request, routeValues, _services, requestLifetime.Token);
                }
                catch (FormatException)
                {
                    return HttpBackendResponse.FromResult(HttpResults.BadRequest());
                }
                catch (ArgumentException)
                {
                    return HttpBackendResponse.FromResult(HttpResults.BadRequest());
                }

                if ((request.Execution == HttpBackendExecution.World) != usesWorld)
                    return HttpBackendResponse.FromResult(HttpResults.InternalServerError());

                Task<HttpResult> worker = usesWorld
                    ? InvokeEndpointAsync(endpoint, context, requestLifetime.Token).AsTask()
                    : Task.Run(
                        async () => await InvokeEndpointAsync(endpoint, context, requestLifetime.Token)
                            .ConfigureAwait(false),
                        CancellationToken.None);
                Track(worker, releaseConcurrency: true);
                workerOwnsConcurrency = true;
                if (usesWorld && !context.WorldEnqueued && !worker.IsCompleted)
                {
                    requestLifetime.Cancel();
                    return HttpBackendResponse.FromResult(HttpResults.InternalServerError());
                }

                HttpResult result;
                try
                {
                    result = await worker.WaitAsync(requestLifetime.Token).ConfigureAwait(false);
                }
                catch (OperationCanceledException) when (requestLifetime.IsCancellationRequested)
                {
                    return HttpBackendResponse.FromResult(
                        _lifetime.IsCancellationRequested
                            ? HttpResults.ServiceUnavailable()
                            : HttpResults.Status(504));
                }
                if (!ResponseWithinLimits(result))
                    result = HttpResults.InternalServerError();
                return HttpBackendResponse.FromResult(result);
            }
            finally
            {
                if (!workerOwnsConcurrency)
                    _concurrency.Release();
            }
        }
        finally
        {
            Interlocked.Decrement(ref _activeDispatches);
        }
    }

    internal void Cancel()
    {
        Volatile.Write(ref _acceptingDispatches, 0);
        _worldRequests.CancelAll(HttpResults.ServiceUnavailable());
        if (Volatile.Read(ref _abandoned) != 0)
            return;
        if (!_lifetime.IsCancellationRequested)
            _lifetime.Cancel();
    }

    internal bool AbandonForPlayExit()
    {
        Volatile.Write(ref _acceptingDispatches, 0);
        _worldRequests.CancelAll(HttpResults.ServiceUnavailable());
        if (Volatile.Read(ref _activeDispatches) != 0 || HasWorkers)
            return false;

        if (Interlocked.Exchange(ref _abandoned, 1) == 0)
        {
            _concurrency.Dispose();
            _lifetime.Dispose();
        }
        return true;
    }

    internal int PumpWorldRequests()
    {
        return _worldRequests.Pump(
            _options.MaxWorldRequestsPerPump,
            _options.MaxWorldWorkBytesPerPump);
    }

    internal int PumpWorldRequests(int maxRequests)
    {
        return _worldRequests.Pump(maxRequests, _options.MaxWorldWorkBytesPerPump);
    }

    internal async ValueTask WaitForWorkersAsync(CancellationToken cancellationToken)
    {
        while (!_workers.IsEmpty)
        {
            Task[] workers = _workers.Values.ToArray();
            if (workers.Length == 0)
                return;
            await Task.WhenAll(workers)
                .WaitAsync(_options.ShutdownTimeout, cancellationToken)
                .ConfigureAwait(false);
        }
    }

    private async ValueTask<HttpResult> InvokeEndpointAsync(
        HttpRouteEndpoint endpoint,
        HttpContext context,
        CancellationToken cancellationToken)
    {
        using HttpHandlerExecutionScope scope = HttpHandlerExecutionScope.Enter();
        try
        {
            HttpResult? result = await endpoint.Pipeline(context).ConfigureAwait(false);
            return result ?? HttpResults.InternalServerError();
        }
        catch (OperationCanceledException) when (cancellationToken.IsCancellationRequested)
        {
            return HttpResults.Status(504);
        }
        catch (Exception exception) when (ScriptBridge.IsDispatchFatal(exception))
        {
            throw;
        }
        catch (Exception exception) when (!ScriptBridge.IsDispatchFatal(exception))
        {
            return HttpResults.InternalServerError();
        }
    }

    private ValueTask<HttpResult> EnqueueWorldAsync(HttpContext context, WorldHttpHandler handler)
    {
        context.MarkWorldEnqueued();
        return _worldRequests.Enqueue(context, handler, context.RequestAborted);
    }

    internal bool HasWorkers => !_workers.IsEmpty;

    internal bool IsQuiesced => Volatile.Read(ref _activeDispatches) == 0 && !HasWorkers;

    private bool TryEnterDispatch()
    {
        if (Volatile.Read(ref _acceptingDispatches) == 0)
            return false;

        Interlocked.Increment(ref _activeDispatches);
        if (Volatile.Read(ref _acceptingDispatches) != 0)
            return true;

        Interlocked.Decrement(ref _activeDispatches);
        return false;
    }

    private void Track(Task task, bool releaseConcurrency)
    {
        long workerId = Interlocked.Increment(ref _nextWorkerId);
        _workers.TryAdd(workerId, task);
        _ = task.ContinueWith(
            static (_, state) =>
            {
                var entry = ((
                    ConcurrentDictionary<long, Task> Workers,
                    long WorkerId,
                    SemaphoreSlim Concurrency,
                    bool ReleaseConcurrency))state!;
                if (entry.ReleaseConcurrency)
                    entry.Concurrency.Release();
                entry.Workers.TryRemove(entry.WorkerId, out Task? _);
            },
            (_workers, workerId, _concurrency, releaseConcurrency),
            CancellationToken.None,
            TaskContinuationOptions.ExecuteSynchronously,
            TaskScheduler.Default);
    }

    private int? ValidateRequest(HttpBackendRequest request)
    {
        if (request.Body.Length > _options.MaxRequestBodyBytes)
            return 413;

        int targetBytes = Encoding.UTF8.GetByteCount(request.Path)
            + Encoding.UTF8.GetByteCount(request.QueryString);
        if (targetBytes > _options.MaxRequestTargetBytes)
            return 414;

        int headerCount = 0;
        long headerBytes = 0;
        foreach ((string name, IReadOnlyList<string> values) in request.Headers)
        {
            headerCount += values.Count;
            headerBytes += Encoding.UTF8.GetByteCount(name);
            foreach (string value in values)
                headerBytes += Encoding.UTF8.GetByteCount(value);
            if (headerCount > _options.MaxRequestHeaders
                || headerBytes > _options.MaxRequestHeaderBytes)
            {
                return 431;
            }
        }
        return null;
    }

    private bool ResponseWithinLimits(HttpResult result)
    {
        if (result.Body.Length > _options.MaxResponseBodyBytes)
            return false;

        int headerCount = 0;
        long headerBytes = 0;
        foreach ((string name, IReadOnlyList<string> values) in result.Headers)
        {
            headerCount += values.Count;
            headerBytes += Encoding.UTF8.GetByteCount(name);
            foreach (string value in values)
                headerBytes += Encoding.UTF8.GetByteCount(value);
            if (headerCount > _options.MaxResponseHeaders
                || headerBytes > _options.MaxResponseHeaderBytes)
            {
                return false;
            }
        }
        return true;
    }

    private TimeSpan GetRequestTimeout(ulong remainingTimeoutMilliseconds)
    {
        if (remainingTimeoutMilliseconds == 0)
            return TimeSpan.Zero;
        if (remainingTimeoutMilliseconds == ulong.MaxValue)
            return _options.RequestTimeout;

        ulong maximumTimeSpanMilliseconds = (ulong)(
            TimeSpan.MaxValue.Ticks / TimeSpan.TicksPerMillisecond);
        if (remainingTimeoutMilliseconds > maximumTimeSpanMilliseconds)
            return _options.RequestTimeout;

        TimeSpan nativeTimeout = TimeSpan.FromMilliseconds(remainingTimeoutMilliseconds);
        return nativeTimeout < _options.RequestTimeout
            ? nativeTimeout
            : _options.RequestTimeout;
    }
}

internal sealed class EmptyHttpServiceProvider : IServiceProvider
{
    internal static readonly EmptyHttpServiceProvider Instance = new();

    private EmptyHttpServiceProvider()
    {
    }

    public object? GetService(Type serviceType)
    {
        ArgumentNullException.ThrowIfNull(serviceType);
        return null;
    }
}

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
