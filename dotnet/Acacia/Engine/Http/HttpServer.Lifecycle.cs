#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_HTTP_SERVER
using System.Runtime.ExceptionServices;

namespace Acacia.Engine.Http;

public sealed partial class HttpServer
{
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
                throw new HttpServerException(
                    HttpServerError.AlreadyRunning,
                    "HTTP routes can only be changed while the server is stopped."
                );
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
            run?.WaitForWorkersAsync(CancellationToken.None).AsTask().GetAwaiter().GetResult();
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
                catch { }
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
            _state =
                retainBackend || workersRemain ? HttpServerState.Stopping
                : failure is null ? HttpServerState.Stopped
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
            ObjectDisposedException.ThrowIf(_lifetimeState != HttpServerLifetimeState.Active, this);
        }
    }

    private void ThrowIfManagedPlayClosing()
    {
        if (_managedPlayClosing)
        {
            throw new InvalidOperationException("HTTP server operations are unavailable during managed play shutdown.");
        }
    }

    internal static bool ResetAllForPlayExit()
    {
        HttpServer[] servers;
        lock (PlayExitSync)
            servers = PlayExitServers.ToArray();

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
                    Console.Error.WriteLine($"[Acacia.Http] Administrative server reset failed: {exception}");
                }
                catch { }
            }
        }

        lock (PlayExitSync)
            return succeeded && PlayExitServers.Count == 0;
    }

    internal static bool QuiesceAllForPlayExit()
    {
        HttpServer[] servers;
        lock (PlayExitSync)
            servers = PlayExitServers.ToArray();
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

    internal static void ResumeAllForPlayGeneration()
    {
        HttpServer[] servers;
        lock (PlayExitSync)
            servers = PlayExitServers.ToArray();
        foreach (HttpServer server in servers)
            server.ResumeForPlayGeneration();
    }

    internal void ResumeForPlayGeneration()
    {
        lock (_sync)
        {
            _managedPlayClosing = false;
        }
    }

    internal static bool CanBeginPlayGeneration
    {
        get
        {
            lock (PlayExitSync)
                return PlayExitServers.Count == 0;
        }
    }

    internal static bool IsTrackedForPlayExitForTests(HttpServer server)
    {
        lock (PlayExitSync)
            return PlayExitServers.Contains(server);
    }

    private static void RegisterForPlayExit(HttpServer server)
    {
        lock (PlayExitSync)
            PlayExitServers.Add(server);
    }

    private static void UnregisterForPlayExit(HttpServer server)
    {
        lock (PlayExitSync)
            PlayExitServers.Remove(server);
    }

    private static IReadOnlyList<HttpBackendRoute> CreateBackendRoutes(IReadOnlyList<HttpRouteDefinition> routes)
    {
        var result = new HttpBackendRoute[routes.Count];
        for (int index = 0; index < routes.Count; index++)
        {
            HttpRouteDefinition route = routes[index];
            result[index] = new HttpBackendRoute(
                route.Method,
                route.Pattern.Template,
                route.WorldHandler is null ? HttpBackendExecution.Service : HttpBackendExecution.World
            );
        }
        return Array.AsReadOnly(result);
    }
}
#endif
