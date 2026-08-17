#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_HTTP
using System.Collections.Concurrent;
using System.Collections.ObjectModel;
using System.Runtime.ExceptionServices;
using System.Text;

namespace Acacia.Engine.Http;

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
#endif
