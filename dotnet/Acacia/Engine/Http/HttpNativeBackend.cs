#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_HTTP
using System.Buffers;
using System.Buffers.Binary;
using System.Collections.Concurrent;
using System.Collections.ObjectModel;
using System.ComponentModel;
using System.Net;
using System.Net.Sockets;
using System.Runtime.CompilerServices;
using System.Runtime.ExceptionServices;
using System.Runtime.InteropServices;
using System.Text;

namespace Acacia.Engine;

public sealed class HttpServerException : Exception
{
    internal HttpServerException(string operation, uint status, string? detail)
        : base(string.IsNullOrEmpty(detail)
            ? $"{operation} failed with native status {status}."
            : $"{operation} failed with native status {status}: {detail}")
    {
        Status = status;
    }

    public uint Status { get; }
}

internal sealed class NativeHttpServerBackend : IHttpServerBackend
{
    private const uint Ok = 0;
    private const uint Backpressure = 202;
    private const uint NoRequest = 203;
    private const uint RequestChanged = 205;
    private const uint StaleCompletion = 206;
    private const uint InvalidResponse = 209;
    private const uint NotRunning = 201;
    private const int MaxRequestsPerPump = 256;
    private const int MaxAbortedRequestsPerPump = 256;
    private const int MaxCompletionsPerPump = 256;
    private const long MaxBytesPerPump = 8L * 1024 * 1024;
    private const long MaxCompletionBytesPerPump = 8L * 1024 * 1024;

    private static readonly object s_activeSync = new();
    private static NativeHttpServerBackend? s_active;

    private readonly ConcurrentQueue<NativeHttpCompletion> _completions = new();
    private readonly NativeHttpRequestCancellations _requestCancellations = new();
    private readonly object _completionBudgetSync = new();
    private readonly object _dispatchSync = new();
    private readonly CancellationTokenSource _lifetime = new();
    private readonly ManualResetEventSlim _dispatchesDrained = new(initialState: true);
    private readonly NativeHttpPumpGate _pumpGate = new();
    private HttpBackendDispatcher? _dispatcher;
    private HttpWorldPump? _worldPump;
    private HttpServerStats _stats = HttpServerStats.Empty;
    private HttpServerOptions? _options;
    private ulong _generation;
    private int _started;
    private int _disposed;
    private int _inflightDispatches;
    private int _stopBegun;
    private long _completionBytes;
    private ExceptionDispatchInfo? _dispatchFatal;

    public ValueTask<HttpBackendBinding> StartAsync(
        HttpServerOptions options,
        IReadOnlyList<HttpBackendRoute> routes,
        HttpBackendDispatcher dispatcher,
        HttpWorldPump worldPump,
        CancellationToken cancellationToken)
    {
        ArgumentNullException.ThrowIfNull(options);
        ArgumentNullException.ThrowIfNull(routes);
        ArgumentNullException.ThrowIfNull(dispatcher);
        ArgumentNullException.ThrowIfNull(worldPump);
        cancellationToken.ThrowIfCancellationRequested();
        ObjectDisposedException.ThrowIf(Volatile.Read(ref _disposed) != 0, this);

        ReserveActiveBackend();
        try
        {
            _options = options;
            _dispatcher = dispatcher;
            _worldPump = worldPump;

            HttpNativeStatus.ThrowIfError(
                HttpNativeMethods.acacia_http_server_clear_routes(),
                "acacia_http_server_clear_routes");
            RegisterRoutes(routes);
            HttpBackendBinding binding = StartNative(options);
            _generation = binding.Generation;
            _stats = HttpServerStats.Empty with { Generation = binding.Generation };
            Volatile.Write(ref _started, 1);
            return ValueTask.FromResult(binding);
        }
        catch
        {
            ReleaseActiveBackend();
            throw;
        }
    }

    public ValueTask StopAsync(CancellationToken cancellationToken)
    {
        cancellationToken.ThrowIfCancellationRequested();
        if (Volatile.Read(ref _started) == 0)
            return ValueTask.CompletedTask;

        if (Interlocked.CompareExchange(ref _stopBegun, 1, 0) == 0)
        {
            try
            {
                HttpNativeStatus.ThrowIfError(
                    HttpNativeMethods.acacia_http_server_set_ready(0),
                    "acacia_http_server_set_ready");
                HttpNativeStatus.ThrowIfError(
                    HttpNativeMethods.acacia_http_server_begin_stop(),
                    "acacia_http_server_begin_stop");
            }
            catch
            {
                Volatile.Write(ref _stopBegun, 0);
                throw;
            }
        }

        HttpServerOptions options = _options
            ?? throw new InvalidOperationException("HTTP server options are not installed.");
        long deadline = CreateDeadline(options.ShutdownTimeout);
        if (!_pumpGate.Enter(Remaining(deadline), cancellationToken))
        {
            throw new TimeoutException(
                "The managed HTTP pump did not quiesce before the shutdown deadline.");
        }

        try
        {
            if (Volatile.Read(ref _started) == 0)
                return ValueTask.CompletedTask;

            DrainAbortedRequests(options.MaxPendingRequests);
            DrainRequests(options.MaxPendingRequests, long.MaxValue);
            DrainAbortedRequests(options.MaxPendingRequests);
            WaitForDispatchesAndFlush(Remaining(deadline), cancellationToken);
            HttpNativeStatus.ThrowIfError(
                HttpNativeMethods.acacia_http_server_stop(),
                "acacia_http_server_stop");
            RefreshStats();

            Volatile.Write(ref _started, 0);
            _lifetime.Cancel();
            DiscardCompletions();
            ReleaseActiveBackend();
        }
        finally
        {
            _pumpGate.Exit();
        }
        return ValueTask.CompletedTask;
    }

    public bool AbandonAfterNativeStop()
    {
        if (!_pumpGate.TryEnter())
            return false;

        try
        {
            if (HasInflightDispatches() || !_requestCancellations.AbandonAll())
                return false;

            DiscardCompletions();
            ReleaseActiveBackend();
            Volatile.Write(ref _stopBegun, 1);
            Volatile.Write(ref _started, 0);
            _dispatcher = null;
            _worldPump = null;
            _options = null;
            _generation = 0;
            Volatile.Write(ref _stats, HttpServerStats.Empty);
            Interlocked.Exchange(ref _dispatchFatal, null);

            if (Interlocked.Exchange(ref _disposed, 1) == 0)
            {
                _dispatchesDrained.Dispose();
                _lifetime.Dispose();
            }
            return true;
        }
        finally
        {
            _pumpGate.Exit();
        }
    }

    public bool QuiesceForPlayExit()
    {
        if (!_pumpGate.TryEnter())
            return false;
        try
        {
            return !HasInflightDispatches();
        }
        finally
        {
            _pumpGate.Exit();
        }
    }

    public void SetReady(bool ready)
    {
        ThrowIfNotStarted();
        HttpNativeStatus.ThrowIfError(
            HttpNativeMethods.acacia_http_server_set_ready(ready ? (byte)1 : (byte)0),
            "acacia_http_server_set_ready");
    }

    public HttpServerStats GetStats() => Volatile.Read(ref _stats);

    public void ReportFatalStartupFailure(string message)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(message);
        byte[] bytes = RuntimeReferenceGuards.StrictUtf8.GetBytes(message);
        unsafe
        {
            fixed (byte* messagePtr = bytes)
            {
                HttpNativeStatus.ThrowIfError(
                    HttpNativeMethods.acacia_http_server_report_fatal_error(
                        messagePtr,
                        bytes.Length),
                    "acacia_http_server_report_fatal_error");
            }
        }
    }

    public async ValueTask DisposeAsync()
    {
        if (Volatile.Read(ref _disposed) != 0)
            return;

        if (Volatile.Read(ref _started) != 0)
            await StopAsync(CancellationToken.None).ConfigureAwait(false);
        if (Interlocked.Exchange(ref _disposed, 1) != 0)
            return;
        _dispatchesDrained.Dispose();
        _lifetime.Dispose();
    }

    private unsafe void ReserveActiveBackend()
    {
        lock (s_activeSync)
        {
            if (s_active is not null)
                throw new InvalidOperationException(
                    "Only one native HTTP server can be active in an Acacia world.");

            delegate* unmanaged[Cdecl]<uint> callback = &PumpFromNative;
            HttpNativeStatus.ThrowIfError(
                HttpNativeMethods.acacia_http_server_register_pump_callback((nint)callback),
                "acacia_http_server_register_pump_callback");

            s_active = this;
        }
    }

    private void ReleaseActiveBackend()
    {
        lock (s_activeSync)
        {
            if (ReferenceEquals(s_active, this))
                s_active = null;
        }
    }

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static uint PumpFromNative()
    {
        NativeHttpServerBackend? backend = Volatile.Read(ref s_active);
        if (backend is null)
            return 0;

        try
        {
            backend.Pump();
            return 0;
        }
        catch (Exception exception)
        {
            try { Console.Error.WriteLine($"[Acacia.Http] Pump failed: {exception}"); }
            catch { }
            return 1;
        }
    }

    private void Pump()
    {
        if (Volatile.Read(ref _started) == 0
            || Volatile.Read(ref _stopBegun) != 0
            || !_pumpGate.TryEnter())
        {
            return;
        }

        try
        {
            if (Volatile.Read(ref _started) == 0
                || Volatile.Read(ref _stopBegun) != 0)
            {
                return;
            }

            Interlocked.Exchange(ref _dispatchFatal, null)?.Throw();

            DrainAbortedRequests(MaxAbortedRequestsPerPump);
            DrainRequests(MaxRequestsPerPump, MaxBytesPerPump);
            DrainAbortedRequests(MaxAbortedRequestsPerPump);
            _worldPump?.Invoke();
            FlushCompletions(MaxCompletionsPerPump, MaxCompletionBytesPerPump);
            RefreshStats();
        }
        finally
        {
            _pumpGate.Exit();
        }
    }

    private void DrainRequests(int maxRequests, long maxBytes)
    {
        HttpBackendDispatcher dispatcher = _dispatcher
            ?? throw new InvalidOperationException("HTTP dispatcher is not installed.");
        HttpServerOptions options = _options
            ?? throw new InvalidOperationException("HTTP server options are not installed.");
        long copiedBytes = 0;

        for (int index = 0; index < maxRequests; index++)
        {
            var probe = new FfiHttpRequestProbe();
            uint status = HttpNativeMethods.acacia_http_server_request_probe(ref probe);
            if (status == NoRequest)
            {
                HttpNativeStatus.ConsumeLastError();
                return;
            }
            HttpNativeStatus.ThrowIfError(status, "acacia_http_server_request_probe");

            if (probe.RequiredBytes > int.MaxValue)
                throw new InvalidOperationException("Native HTTP request frame exceeds managed addressable memory.");
            if (index > 0 && copiedBytes + (long)probe.RequiredBytes > maxBytes)
                return;

            int required = checked((int)probe.RequiredBytes);
            byte[] buffer = ArrayPool<byte>.Shared.Rent(Math.Max(required, 1));
            try
            {
                ulong written;
                unsafe
                {
                    fixed (byte* output = buffer)
                    {
                        status = HttpNativeMethods.acacia_http_server_request_copy(
                            probe.Generation,
                            probe.RequestId,
                            output,
                            (ulong)buffer.Length,
                            out written);
                    }
                }

                if (status == RequestChanged)
                {
                    HttpNativeStatus.ConsumeLastError();
                    continue;
                }
                if (status == Backpressure)
                {
                    HttpNativeStatus.ConsumeLastError();
                    return;
                }
                HttpNativeStatus.ThrowIfError(status, "acacia_http_server_request_copy");
                if (written > (ulong)required || written > (ulong)buffer.Length)
                    throw new InvalidDataException("Native HTTP request copy returned an invalid length.");

                copiedBytes += (long)written;
                try
                {
                    HttpBackendRequest request = HttpNativeWire.DecodeRequest(
                        buffer.AsSpan(0, checked((int)written)),
                        probe.Generation,
                        probe.RequestId,
                        options);
                    QueueDispatch(dispatcher, request, probe.Generation, probe.RequestId);
                }
                catch (Exception exception) when (
                    exception is ArgumentException
                    or EncoderFallbackException
                    or DecoderFallbackException
                    or InvalidDataException
                    or OverflowException)
                {
                    QueueErrorCompletion(
                        probe.Generation,
                        probe.RequestId,
                        400);
                }
            }
            finally
            {
                ArrayPool<byte>.Shared.Return(buffer, clearArray: true);
            }
        }
    }

    private void QueueDispatch(
        HttpBackendDispatcher dispatcher,
        HttpBackendRequest request,
        ulong generation,
        ulong requestId)
    {
        NativeHttpRequestCancellations.Lease cancellation =
            _requestCancellations.Register(generation, requestId, _lifetime.Token);
        lock (_dispatchSync)
        {
            if (++_inflightDispatches == 1)
                _dispatchesDrained.Reset();
        }
        _ = CompleteDispatchAsync(
            dispatcher,
            request,
            generation,
            requestId,
            cancellation);
    }

    private async Task CompleteDispatchAsync(
        HttpBackendDispatcher dispatcher,
        HttpBackendRequest request,
        ulong generation,
        ulong requestId,
        NativeHttpRequestCancellations.Lease cancellation)
    {
        try
        {
            HttpBackendResponse response = await dispatcher(request, cancellation.Token)
                .ConfigureAwait(false);
            if (cancellation.TryBeginCompletion())
                QueueCompletion(generation, requestId, response);
        }
        catch (OperationCanceledException) when (_lifetime.IsCancellationRequested)
        {
            if (cancellation.TryBeginCompletion())
                QueueErrorCompletion(generation, requestId, 503);
        }
        catch (Exception exception) when (ScriptBridge.IsDispatchFatal(exception))
        {
            Interlocked.CompareExchange(
                ref _dispatchFatal,
                ExceptionDispatchInfo.Capture(exception),
                null);
        }
        catch (Exception exception) when (!ScriptBridge.IsDispatchFatal(exception))
        {
            if (cancellation.TryBeginCompletion())
                QueueErrorCompletion(generation, requestId, 500);
        }
        finally
        {
            try
            {
                cancellation.Dispose();
            }
            finally
            {
                lock (_dispatchSync)
                {
                    if (--_inflightDispatches == 0)
                        _dispatchesDrained.Set();
                }
            }
        }
    }

    private void WaitForDispatchesAndFlush(
        TimeSpan timeout,
        CancellationToken cancellationToken)
    {
        long deadline = Environment.TickCount64 + checked((long)Math.Ceiling(timeout.TotalMilliseconds));
        while (HasInflightDispatches())
        {
            cancellationToken.ThrowIfCancellationRequested();
            DrainAbortedRequests(MaxAbortedRequestsPerPump);
            FlushCompletions(int.MaxValue, long.MaxValue);
            long remaining = deadline - Environment.TickCount64;
            if (remaining <= 0)
                throw new TimeoutException("Managed HTTP requests did not drain before the shutdown deadline.");
            _dispatchesDrained.Wait(
                TimeSpan.FromMilliseconds(Math.Min(remaining, 2)),
                cancellationToken);
        }
        DrainAbortedRequests(MaxAbortedRequestsPerPump);
        FlushCompletions(int.MaxValue, long.MaxValue);
    }

    private bool HasInflightDispatches()
    {
        lock (_dispatchSync)
            return _inflightDispatches != 0;
    }

    private unsafe int DrainAbortedRequests(int maxRequests)
    {
        if (maxRequests <= 0)
            return 0;

        const int batchCapacity = 64;
        int drained = 0;
        Span<FfiHttpRequestAborted> batch = stackalloc FfiHttpRequestAborted[batchCapacity];
        while (drained < maxRequests)
        {
            int capacity = Math.Min(batch.Length, maxRequests - drained);
            ulong written;
            uint status;
            fixed (FfiHttpRequestAborted* output = batch)
            {
                status = HttpNativeMethods.acacia_http_server_aborted_drain(
                    output,
                    checked((ulong)capacity),
                    out written);
            }
            HttpNativeStatus.ThrowIfError(status, "acacia_http_server_aborted_drain");
            if (written > (ulong)capacity)
                throw new InvalidDataException("Native HTTP abort drain returned an invalid count.");

            int count = checked((int)written);
            for (int index = 0; index < count; index++)
            {
                FfiHttpRequestAborted aborted = batch[index];
                _requestCancellations.Cancel(aborted.Generation, aborted.RequestId);
            }
            drained += count;
            if (count < capacity)
                break;
        }
        return drained;
    }

    private void FlushCompletions(int maxCompletions, long maxBytes)
    {
        long completedBytes = 0;
        for (int index = 0; index < maxCompletions; index++)
        {
            if (!_completions.TryPeek(out NativeHttpCompletion? next))
                return;
            long nextBytes = next.EstimatedBytes;
            if (index > 0 && completedBytes + nextBytes > maxBytes)
                return;
            if (!_completions.TryDequeue(out NativeHttpCompletion? completion))
                continue;
            long completionBytes = completion.EstimatedBytes;
            completedBytes = checked(completedBytes + completionBytes);
            try
            {
                if (completion.Generation != _generation)
                    continue;

                uint status;
                try
                {
                    status = CompleteNative(completion);
                }
                catch (Exception exception) when (
                    exception is ArgumentException
                    or EncoderFallbackException
                    or DecoderFallbackException
                    or InvalidDataException
                    or OverflowException)
                {
                    status = CompleteNative(NativeHttpCompletion.Error(
                        completion.Generation,
                        completion.RequestId,
                        500));
                }

                if (status is StaleCompletion or NotRunning)
                {
                    HttpNativeStatus.ConsumeLastError();
                    continue;
                }
                if (status == InvalidResponse)
                {
                    HttpNativeStatus.ConsumeLastError();
                    status = CompleteNative(NativeHttpCompletion.Error(
                        completion.Generation,
                        completion.RequestId,
                        500));
                }
                HttpNativeStatus.ThrowIfError(status, "acacia_http_server_complete");
            }
            finally
            {
                ReleaseCompletionBytes(completionBytes);
            }
        }
    }

    private void QueueCompletion(
        ulong generation,
        ulong requestId,
        HttpBackendResponse response)
    {
        long requiredBytes = NativeHttpCompletion.EstimateBytes(response);
        if (!TryReserveCompletionBytes(requiredBytes))
        {
            QueueErrorCompletion(generation, requestId, 503);
            return;
        }

        try
        {
            NativeHttpCompletion completion = NativeHttpCompletion.Create(
                generation,
                requestId,
                response);
            _completions.Enqueue(completion);
        }
        catch
        {
            ReleaseCompletionBytes(requiredBytes);
            throw;
        }
    }

    private bool QueueErrorCompletion(ulong generation, ulong requestId, ushort statusCode)
    {
        NativeHttpCompletion completion = NativeHttpCompletion.Error(
            generation,
            requestId,
            statusCode);
        long requiredBytes = completion.EstimatedBytes;
        if (!TryReserveCompletionBytes(requiredBytes))
            return false;

        try
        {
            _completions.Enqueue(completion);
            return true;
        }
        catch
        {
            ReleaseCompletionBytes(requiredBytes);
            throw;
        }
    }

    internal void ConfigureCompletionBudgetForTests(long maxPendingBytes)
    {
        _options = new HttpServerOptions { MaxPendingBytes = maxPendingBytes };
    }

    internal bool QueueErrorCompletionForTests(ulong requestId, ushort statusCode) =>
        QueueErrorCompletion(1, requestId, statusCode);

    internal void QueueCompletionForTests(ulong requestId, HttpBackendResponse response) =>
        QueueCompletion(1, requestId, response);

    internal long CompletionBytesForTests
    {
        get
        {
            lock (_completionBudgetSync)
                return _completionBytes;
        }
    }

    internal int CompletionCountForTests => _completions.Count;

    private bool TryReserveCompletionBytes(long requiredBytes)
    {
        HttpServerOptions options = _options
            ?? throw new InvalidOperationException("HTTP server options are not installed.");
        lock (_completionBudgetSync)
        {
            if (requiredBytes > options.MaxPendingBytes - _completionBytes)
                return false;
            _completionBytes += requiredBytes;
            return true;
        }
    }

    private void ReleaseCompletionBytes(long releasedBytes)
    {
        lock (_completionBudgetSync)
        {
            _completionBytes -= releasedBytes;
            if (_completionBytes < 0)
                throw new InvalidOperationException("HTTP completion byte accounting underflowed.");
        }
    }

    private void DiscardCompletions()
    {
        while (_completions.TryDequeue(out NativeHttpCompletion? completion))
            ReleaseCompletionBytes(completion.EstimatedBytes);
    }

    private static long CreateDeadline(TimeSpan timeout) =>
        Environment.TickCount64 + checked((long)Math.Ceiling(timeout.TotalMilliseconds));

    private static TimeSpan Remaining(long deadline)
    {
        long remainingMilliseconds = deadline - Environment.TickCount64;
        if (remainingMilliseconds <= 0)
            return TimeSpan.Zero;
        return TimeSpan.FromMilliseconds(remainingMilliseconds);
    }

    private static unsafe uint CompleteNative(NativeHttpCompletion completion)
    {
        byte[] headerFrame = HttpNativeWire.EncodeResponseHeaders(completion.Headers);
        fixed (byte* headers = headerFrame)
        fixed (byte* body = completion.Body)
        {
            return HttpNativeMethods.acacia_http_server_complete(
                completion.Generation,
                completion.RequestId,
                completion.StatusCode,
                headers,
                (ulong)headerFrame.Length,
                body,
                (ulong)completion.Body.Length);
        }
    }

    private void RefreshStats()
    {
        var native = new FfiHttpStats();
        HttpNativeStatus.ThrowIfError(
            HttpNativeMethods.acacia_http_server_stats(ref native),
            "acacia_http_server_stats");
        Volatile.Write(ref _stats, native.ToManaged());
    }

    private void RegisterRoutes(IReadOnlyList<HttpBackendRoute> routes)
    {
        foreach (HttpBackendRoute route in routes)
        {
            byte[] method = RuntimeReferenceGuards.StrictUtf8.GetBytes(route.Method);
            byte[] pattern = RuntimeReferenceGuards.StrictUtf8.GetBytes(route.Pattern);
            unsafe
            {
                fixed (byte* methodPtr = method)
                fixed (byte* patternPtr = pattern)
                {
                    HttpNativeStatus.ThrowIfError(
                        HttpNativeMethods.acacia_http_server_register_route(
                            methodPtr,
                            method.Length,
                            patternPtr,
                            pattern.Length,
                            (byte)route.Execution,
                            out _),
                        "acacia_http_server_register_route");
                }
            }
        }
    }

    private static HttpBackendBinding StartNative(HttpServerOptions options)
    {
        IPAddress address = ResolveBindAddress(options.Host);
        string bindAddress = new IPEndPoint(address, options.Port).ToString();
        byte[] bindBytes = RuntimeReferenceGuards.StrictUtf8.GetBytes(bindAddress);
        FfiHttpServerConfig config = FfiHttpServerConfig.From(options);
        var info = new FfiHttpStartInfo();

        bool started = false;
        try
        {
            unsafe
            {
                fixed (byte* bindPtr = bindBytes)
                {
                    HttpNativeStatus.ThrowIfError(
                        HttpNativeMethods.acacia_http_server_start(
                            bindPtr,
                            bindBytes.Length,
                            ref config,
                            ref info),
                        "acacia_http_server_start");
                }
            }
            started = true;

            string boundAddress = ReadBoundAddress();
            IPEndPoint endpoint;
            endpoint = IPEndPoint.Parse(boundAddress);
            return new HttpBackendBinding(
                endpoint.Address.ToString(),
                checked((ushort)endpoint.Port),
                info.Generation);
        }
        catch (Exception exception)
        {
            if (started)
            {
                uint stopStatus = HttpNativeMethods.acacia_http_server_stop();
                if (stopStatus != Ok)
                    HttpNativeStatus.ConsumeLastError();
            }
            if (exception is FormatException)
                throw new InvalidDataException("Native HTTP server returned an invalid bound address.", exception);
            throw;
        }
    }

    private static IPAddress ResolveBindAddress(string host)
    {
        if (IPAddress.TryParse(host, out IPAddress? address))
            return address;
        if (string.Equals(host, "localhost", StringComparison.OrdinalIgnoreCase))
            return IPAddress.Loopback;

        IPAddress[] addresses = Dns.GetHostAddresses(host);
        return addresses.FirstOrDefault(candidate => candidate.AddressFamily == AddressFamily.InterNetwork)
            ?? addresses.FirstOrDefault()
            ?? throw new SocketException((int)SocketError.HostNotFound);
    }

    private static unsafe string ReadBoundAddress()
    {
        ulong required;
        HttpNativeStatus.ThrowIfError(
            HttpNativeMethods.acacia_http_server_bound_address(null, 0, out required),
            "acacia_http_server_bound_address");
        if (required is 0 or > 128)
            throw new InvalidDataException("Native HTTP server returned an invalid bound-address length.");

        byte[] bytes = new byte[checked((int)required)];
        fixed (byte* output = bytes)
        {
            HttpNativeStatus.ThrowIfError(
                HttpNativeMethods.acacia_http_server_bound_address(
                    output,
                    (ulong)bytes.Length,
                    out ulong confirmed),
                "acacia_http_server_bound_address");
            if (confirmed != required)
                throw new InvalidDataException("Native HTTP bound address changed during retrieval.");
        }
        return RuntimeReferenceGuards.StrictUtf8.GetString(bytes);
    }

    private void ThrowIfNotStarted()
    {
        ObjectDisposedException.ThrowIf(Volatile.Read(ref _disposed) != 0, this);
        if (Volatile.Read(ref _started) == 0)
            throw new InvalidOperationException("The native HTTP server is not running.");
    }
}

internal sealed record NativeHttpCompletion(
    ulong Generation,
    ulong RequestId,
    ushort StatusCode,
    byte[] Body,
    IReadOnlyList<KeyValuePair<string, string>> Headers)
{
    internal static long EstimateBytes(HttpBackendResponse response)
    {
        long bytes = response.Body.Length + 12L;
        foreach ((string name, IReadOnlyList<string> values) in response.Headers)
        {
            int nameBytes = Encoding.UTF8.GetByteCount(name);
            foreach (string value in values)
            {
                bytes = checked(bytes + 8 + nameBytes + Encoding.UTF8.GetByteCount(value));
            }
        }
        return bytes;
    }

    internal long EstimatedBytes
    {
        get
        {
            long bytes = Body.Length + 12L;
            foreach (KeyValuePair<string, string> header in Headers)
            {
                bytes = checked(
                    bytes
                    + 8
                    + Encoding.UTF8.GetByteCount(header.Key)
                    + Encoding.UTF8.GetByteCount(header.Value));
            }
            return bytes;
        }
    }

    internal static NativeHttpCompletion Create(
        ulong generation,
        ulong requestId,
        HttpBackendResponse response)
    {
        var headers = new List<KeyValuePair<string, string>>();
        foreach ((string name, IReadOnlyList<string> values) in response.Headers)
        {
            foreach (string value in values)
                headers.Add(new KeyValuePair<string, string>(name, value));
        }
        return new NativeHttpCompletion(
            generation,
            requestId,
            checked((ushort)response.StatusCode),
            response.Body.ToArray(),
            headers.AsReadOnly());
    }

    internal static NativeHttpCompletion Error(ulong generation, ulong requestId, ushort statusCode) =>
        new(generation, requestId, statusCode, Array.Empty<byte>(), Array.Empty<KeyValuePair<string, string>>());
}

internal static class HttpNativeWire
{
    private static ReadOnlySpan<byte> RequestMagic => "AHRQ"u8;
    private static ReadOnlySpan<byte> ResponseMagic => "AHRS"u8;

    internal static HttpBackendRequest DecodeRequest(
        ReadOnlySpan<byte> frame,
        ulong expectedGeneration,
        ulong expectedRequestId,
        HttpServerOptions options)
    {
        var reader = new HttpNativeFrameReader(frame);
        if (!reader.ReadBytes(4).SequenceEqual(RequestMagic))
            throw new InvalidDataException("Invalid native HTTP request frame magic.");
        if (reader.ReadUInt16() != 2)
            throw new InvalidDataException("Unsupported native HTTP request frame version.");
        byte execution = reader.ReadByte();
        if (execution > 1 || reader.ReadByte() != 0)
            throw new InvalidDataException("Invalid native HTTP request frame flags.");

        ulong generation = reader.ReadUInt64();
        ulong requestId = reader.ReadUInt64();
        _ = reader.ReadUInt64();
        ulong remainingTimeoutMilliseconds = reader.ReadUInt64();
        if (generation != expectedGeneration || requestId != expectedRequestId)
            throw new InvalidDataException("Native HTTP request identity changed during copy.");

        int methodLength = reader.ReadLength();
        int targetLength = reader.ReadLength();
        int remoteLength = reader.ReadLength();
        int headerCount = reader.ReadLength();
        int parameterCount = reader.ReadLength();
        int bodyLength = reader.ReadLength();
        if (headerCount > options.MaxRequestHeaders
            || targetLength > options.MaxRequestTargetBytes
            || bodyLength > options.MaxRequestBodyBytes)
        {
            throw new InvalidDataException("Native HTTP request exceeds configured managed limits.");
        }

        string method = reader.ReadUtf8(methodLength);
        string target = reader.ReadUtf8(targetLength);
        string remote = reader.ReadUtf8(remoteLength);
        var mutableHeaders = new Dictionary<string, List<string>>(StringComparer.OrdinalIgnoreCase);
        for (int index = 0; index < headerCount; index++)
        {
            int nameLength = reader.ReadLength();
            int valueLength = reader.ReadLength();
            string name = reader.ReadUtf8(nameLength);
            string value = reader.ReadUtf8(valueLength);
            if (!mutableHeaders.TryGetValue(name, out List<string>? values))
            {
                values = new List<string>();
                mutableHeaders.Add(name, values);
            }
            values.Add(value);
        }
        for (int index = 0; index < parameterCount; index++)
        {
            int nameLength = reader.ReadLength();
            int valueLength = reader.ReadLength();
            _ = reader.ReadUtf8(nameLength);
            _ = reader.ReadUtf8(valueLength);
        }

        byte[] body = reader.ReadBytes(bodyLength).ToArray();
        if (!reader.IsEmpty)
            throw new InvalidDataException("Native HTTP request frame has trailing bytes.");

        int queryIndex = target.IndexOf('?');
        string path = queryIndex < 0 ? target : target[..queryIndex];
        string queryString = queryIndex < 0 ? "" : target[queryIndex..];
        if (path.Length == 0 || path[0] != '/')
            throw new InvalidDataException("Native HTTP request target must contain an absolute path.");

        var headers = new Dictionary<string, IReadOnlyList<string>>(
            mutableHeaders.Count,
            StringComparer.OrdinalIgnoreCase);
        foreach ((string name, List<string> values) in mutableHeaders)
            headers.Add(name, Array.AsReadOnly(values.ToArray()));
        return new HttpBackendRequest(
            method,
            (HttpBackendExecution)execution,
            path,
            queryString,
            new ReadOnlyDictionary<string, IReadOnlyList<string>>(headers),
            body,
            remote.Length == 0 ? null : remote,
            remainingTimeoutMilliseconds);
    }

    internal static byte[] EncodeResponseHeaders(
        IReadOnlyList<KeyValuePair<string, string>> headers)
    {
        var encoded = new (byte[] Name, byte[] Value)[headers.Count];
        int length = 12;
        for (int index = 0; index < headers.Count; index++)
        {
            KeyValuePair<string, string> header = headers[index];
            byte[] name = RuntimeReferenceGuards.StrictUtf8.GetBytes(header.Key);
            byte[] value = RuntimeReferenceGuards.StrictUtf8.GetBytes(header.Value);
            encoded[index] = (name, value);
            length = checked(length + 8 + name.Length + value.Length);
        }

        byte[] frame = new byte[length];
        ResponseMagic.CopyTo(frame);
        BinaryPrimitives.WriteUInt16LittleEndian(frame.AsSpan(4), 1);
        BinaryPrimitives.WriteUInt16LittleEndian(frame.AsSpan(6), 0);
        BinaryPrimitives.WriteUInt32LittleEndian(frame.AsSpan(8), checked((uint)headers.Count));
        int offset = 12;
        foreach ((byte[] name, byte[] value) in encoded)
        {
            BinaryPrimitives.WriteUInt32LittleEndian(frame.AsSpan(offset), checked((uint)name.Length));
            BinaryPrimitives.WriteUInt32LittleEndian(frame.AsSpan(offset + 4), checked((uint)value.Length));
            offset += 8;
            name.CopyTo(frame, offset);
            offset += name.Length;
            value.CopyTo(frame, offset);
            offset += value.Length;
        }
        return frame;
    }
}

internal ref struct HttpNativeFrameReader
{
    private readonly ReadOnlySpan<byte> _frame;
    private int _offset;

    internal HttpNativeFrameReader(ReadOnlySpan<byte> frame)
    {
        _frame = frame;
        _offset = 0;
    }

    internal bool IsEmpty => _offset == _frame.Length;

    internal byte ReadByte() => ReadBytes(1)[0];

    internal ushort ReadUInt16() => BinaryPrimitives.ReadUInt16LittleEndian(ReadBytes(2));

    internal uint ReadUInt32() => BinaryPrimitives.ReadUInt32LittleEndian(ReadBytes(4));

    internal ulong ReadUInt64() => BinaryPrimitives.ReadUInt64LittleEndian(ReadBytes(8));

    internal int ReadLength()
    {
        uint value = ReadUInt32();
        if (value > int.MaxValue)
            throw new InvalidDataException("Native HTTP frame length exceeds managed addressable memory.");
        return (int)value;
    }

    internal string ReadUtf8(int length) =>
        RuntimeReferenceGuards.StrictUtf8.GetString(ReadBytes(length));

    internal ReadOnlySpan<byte> ReadBytes(int length)
    {
        if (length < 0 || length > _frame.Length - _offset)
            throw new InvalidDataException("Native HTTP frame is truncated.");
        ReadOnlySpan<byte> result = _frame.Slice(_offset, length);
        _offset += length;
        return result;
    }
}

[StructLayout(LayoutKind.Sequential)]
internal struct FfiHttpLimits
{
    internal ulong MaxRequestTargetBytes;
    internal ulong MaxRequestHeaders;
    internal ulong MaxRequestHeaderBytes;
    internal ulong MaxRequestBodyBytes;
    internal ulong MaxResponseHeaders;
    internal ulong MaxResponseHeaderBytes;
    internal ulong MaxResponseBodyBytes;
    internal ulong MaxPendingRequests;
    internal ulong MaxPendingBytes;
    internal ulong MaxConnections;
    internal ulong MaxConcurrentRequests;
    internal ulong RequestTimeoutMilliseconds;
}

[StructLayout(LayoutKind.Sequential)]
internal struct FfiHttpServerConfig
{
    internal FfiHttpLimits Limits;
    internal ulong ShutdownGraceMilliseconds;

    internal static FfiHttpServerConfig From(HttpServerOptions options) => new()
    {
        Limits = new FfiHttpLimits
        {
            MaxRequestTargetBytes = checked((ulong)options.MaxRequestTargetBytes),
            MaxRequestHeaders = checked((ulong)options.MaxRequestHeaders),
            MaxRequestHeaderBytes = checked((ulong)options.MaxRequestHeaderBytes),
            MaxRequestBodyBytes = checked((ulong)options.MaxRequestBodyBytes),
            MaxResponseHeaders = checked((ulong)options.MaxResponseHeaders),
            MaxResponseHeaderBytes = checked((ulong)options.MaxResponseHeaderBytes),
            MaxResponseBodyBytes = checked((ulong)options.MaxResponseBodyBytes),
            MaxPendingRequests = checked((ulong)options.MaxPendingRequests),
            MaxPendingBytes = checked((ulong)options.MaxPendingBytes),
            MaxConnections = checked((ulong)options.MaxConnections),
            MaxConcurrentRequests = checked((ulong)options.MaxConcurrentRequests),
            RequestTimeoutMilliseconds = checked((ulong)Math.Ceiling(options.RequestTimeout.TotalMilliseconds)),
        },
        ShutdownGraceMilliseconds = checked((ulong)Math.Ceiling(options.ShutdownTimeout.TotalMilliseconds)),
    };
}

[StructLayout(LayoutKind.Sequential)]
internal struct FfiHttpStartInfo
{
    internal ulong Generation;
}

[StructLayout(LayoutKind.Sequential)]
internal struct FfiHttpRequestProbe
{
    internal ulong Generation;
    internal ulong RequestId;
    internal ulong RequiredBytes;
}

[StructLayout(LayoutKind.Sequential)]
internal struct FfiHttpRequestAborted
{
    internal ulong Generation;
    internal ulong RequestId;
}

[StructLayout(LayoutKind.Sequential)]
internal struct FfiHttpStats
{
    internal ulong Generation;
    internal ulong AcceptedConnections;
    internal ulong ActiveConnections;
    internal ulong RejectedConnections;
    internal ulong ReceivedRequests;
    internal ulong AcceptedRequests;
    internal ulong CompletedRequests;
    internal ulong RejectedRequests;
    internal ulong TimedOutRequests;
    internal ulong AbortedRequests;
    internal ulong RequestBytes;
    internal ulong ResponseBytes;
    internal ulong ActiveRequests;
    internal ulong PendingRequests;
    internal ulong PendingBytes;
    internal ulong QueuedRequests;
    internal ulong PeakPendingRequests;
    internal ulong PeakPendingBytes;

    internal readonly HttpServerStats ToManaged() => new(
        Generation,
        AcceptedConnections,
        ActiveConnections,
        RejectedConnections,
        ReceivedRequests,
        AcceptedRequests,
        CompletedRequests,
        RejectedRequests,
        TimedOutRequests,
        AbortedRequests,
        RequestBytes,
        ResponseBytes,
        ActiveRequests,
        PendingRequests,
        PendingBytes,
        QueuedRequests,
        PeakPendingRequests,
        PeakPendingBytes);
}

internal static partial class HttpNativeMethods
{
    private const string LibraryName = "acacia_http";

    static HttpNativeMethods()
    {
        NativeLibraryResolver.EnsureInstalled();
    }

    [LibraryImport(LibraryName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static unsafe partial uint acacia_http_server_register_route(
        byte* methodPtr,
        int methodLen,
        byte* templatePtr,
        int templateLen,
        byte execution,
        out ulong routeId);

    [LibraryImport(LibraryName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial uint acacia_http_server_clear_routes();

    [LibraryImport(LibraryName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static unsafe partial uint acacia_http_server_start(
        byte* bindAddressPtr,
        int bindAddressLen,
        ref FfiHttpServerConfig config,
        ref FfiHttpStartInfo info);

    [LibraryImport(LibraryName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial uint acacia_http_server_stop();

    [LibraryImport(LibraryName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial uint acacia_http_server_begin_stop();

    [LibraryImport(LibraryName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static unsafe partial uint acacia_http_server_report_fatal_error(
        byte* message,
        int messageLength);

    [LibraryImport(LibraryName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial uint acacia_http_server_set_ready(byte ready);

    [LibraryImport(LibraryName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static unsafe partial uint acacia_http_server_bound_address(
        byte* output,
        ulong capacity,
        out ulong required);

    [LibraryImport(LibraryName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial uint acacia_http_server_stats(ref FfiHttpStats stats);

    [LibraryImport(LibraryName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial uint acacia_http_server_request_probe(ref FfiHttpRequestProbe probe);

    [LibraryImport(LibraryName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static unsafe partial uint acacia_http_server_request_copy(
        ulong generation,
        ulong requestId,
        byte* output,
        ulong capacity,
        out ulong written);

    [LibraryImport(LibraryName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static unsafe partial uint acacia_http_server_aborted_drain(
        FfiHttpRequestAborted* output,
        ulong capacity,
        out ulong written);

    [LibraryImport(LibraryName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static unsafe partial uint acacia_http_server_complete(
        ulong generation,
        ulong requestId,
        ushort status,
        byte* headerFrame,
        ulong headerFrameLength,
        byte* body,
        ulong bodyLength);

    [LibraryImport(LibraryName)]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial uint acacia_http_server_register_pump_callback(nint callback);

    [LibraryImport(LibraryName, EntryPoint = "acacia_get_last_error")]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static unsafe partial int acacia_http_get_last_error(byte* output, int capacity);

    [LibraryImport(LibraryName, EntryPoint = "acacia_clear_error")]
    [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
    internal static partial void acacia_http_clear_error();
}

internal sealed class NativeHttpRequestCancellations
{
    private readonly ConcurrentDictionary<RequestKey, Entry> _entries = new();
    private readonly object _sync = new();
    private bool _abandoned;

    internal Lease Register(
        ulong generation,
        ulong requestId,
        CancellationToken lifetime)
    {
        var key = new RequestKey(generation, requestId);
        var entry = new Entry(lifetime);
        lock (_sync)
        {
            if (_abandoned)
            {
                entry.Dispose();
                throw new ObjectDisposedException(nameof(NativeHttpRequestCancellations));
            }
            if (!_entries.TryAdd(key, entry))
            {
                entry.Dispose();
                throw new InvalidOperationException("Native HTTP request cancellation key was reused.");
            }
        }
        return new Lease(this, key, entry);
    }

    internal bool Cancel(ulong generation, ulong requestId)
    {
        lock (_sync)
        {
            if (!_entries.TryGetValue(new RequestKey(generation, requestId), out Entry? entry))
                return false;
            entry.Abort();
            return true;
        }
    }

    internal bool AbandonAll()
    {
        lock (_sync)
        {
            Entry[] entries = _entries.Values.ToArray();
            if (entries.Any(static entry => !entry.CanAbandon))
                return false;

            _abandoned = true;
            _entries.Clear();
            foreach (Entry entry in entries)
                entry.Abandon();
            return true;
        }
    }

    internal int Count
    {
        get
        {
            lock (_sync)
                return _entries.Count;
        }
    }

    private void Release(RequestKey key, Entry entry)
    {
        lock (_sync)
        {
            if (_entries.TryRemove(key, out Entry? removed))
            {
                if (!ReferenceEquals(removed, entry))
                {
                    throw new InvalidOperationException(
                        "Native HTTP request cancellation lease changed ownership.");
                }
                entry.Dispose();
            }
        }
    }

    internal readonly record struct RequestKey(ulong Generation, ulong RequestId);

    internal sealed class Lease : IDisposable
    {
        private readonly NativeHttpRequestCancellations _owner;
        private readonly RequestKey _key;
        private Entry? _entry;

        internal Lease(
            NativeHttpRequestCancellations owner,
            RequestKey key,
            Entry entry)
        {
            _owner = owner;
            _key = key;
            _entry = entry;
        }

        internal CancellationToken Token => Volatile.Read(ref _entry)?.Token
            ?? throw new ObjectDisposedException(nameof(Lease));

        internal bool TryBeginCompletion()
        {
            Entry entry = Volatile.Read(ref _entry)
                ?? throw new ObjectDisposedException(nameof(Lease));
            return entry.TryBeginCompletion();
        }

        public void Dispose()
        {
            Entry? entry = Interlocked.Exchange(ref _entry, null);
            if (entry is not null)
                _owner.Release(_key, entry);
        }
    }

    internal sealed class Entry : IDisposable
    {
        private const int Active = 0;
        private const int Aborted = 1;
        private const int Completing = 2;

        private readonly object _sync = new();
        private CancellationTokenSource? _source;
        private Task? _cancellation;
        private int _outcome;

        internal Entry(CancellationToken lifetime)
        {
            _source = CancellationTokenSource.CreateLinkedTokenSource(lifetime);
        }

        internal CancellationToken Token
        {
            get
            {
                lock (_sync)
                {
                    return _source?.Token
                        ?? throw new ObjectDisposedException(nameof(Entry));
                }
            }
        }

        internal bool TryBeginCompletion() =>
            Interlocked.CompareExchange(ref _outcome, Completing, Active) == Active;

        internal bool CanAbandon
        {
            get
            {
                lock (_sync)
                    return _cancellation is null || _cancellation.IsCompleted;
            }
        }

        internal void Abandon()
        {
            CancellationTokenSource? source;
            lock (_sync)
            {
                Interlocked.Exchange(ref _outcome, Aborted);
                source = _source;
                _source = null;
                _cancellation = null;
            }
            source?.Dispose();
        }

        internal void Abort()
        {
            if (Interlocked.CompareExchange(ref _outcome, Aborted, Active) != Active)
                return;

            Task? cancellation = null;
            lock (_sync)
            {
                if (_source is not null)
                {
                    cancellation = _source.CancelAsync();
                    _cancellation = cancellation;
                }
            }

            if (cancellation is not null && !cancellation.IsCompletedSuccessfully)
                _ = ObserveCancellationAsync(cancellation);
        }

        public void Dispose()
        {
            CancellationTokenSource? source;
            Task? cancellation;
            lock (_sync)
            {
                source = _source;
                _source = null;
                cancellation = _cancellation;
            }

            if (source is null)
                return;
            if (cancellation is null || cancellation.IsCompleted)
            {
                source.Dispose();
                return;
            }
            _ = DisposeAfterCancellationAsync(source, cancellation);
        }

        private static async Task ObserveCancellationAsync(Task cancellation)
        {
            try { await cancellation.ConfigureAwait(false); }
            catch { }
        }

        private static async Task DisposeAfterCancellationAsync(
            CancellationTokenSource source,
            Task cancellation)
        {
            try { await cancellation.ConfigureAwait(false); }
            catch { }
            source.Dispose();
        }
    }
}

internal sealed class NativeHttpPumpGate
{
    private readonly SemaphoreSlim _gate = new(1, 1);

    internal bool TryEnter() => _gate.Wait(0);

    internal bool Enter(TimeSpan timeout, CancellationToken cancellationToken) =>
        _gate.Wait(timeout, cancellationToken);

    internal void Exit() => _gate.Release();
}

internal static class HttpNativeStatus
{
    internal static void ThrowIfError(uint status, string operation)
    {
        if (status == 0)
            return;
        throw new HttpServerException(operation, status, TakeLastError());
    }

    internal static void ConsumeLastError()
    {
        _ = TakeLastError();
    }

    private static unsafe string? TakeLastError()
    {
        int required = HttpNativeMethods.acacia_http_get_last_error(null, 0);
        if (required <= 1)
        {
            HttpNativeMethods.acacia_http_clear_error();
            return null;
        }
        if (required > 64 * 1024)
        {
            HttpNativeMethods.acacia_http_clear_error();
            return "native error detail exceeded the 64 KiB diagnostic limit";
        }

        byte[] buffer = ArrayPool<byte>.Shared.Rent(required);
        try
        {
            fixed (byte* output = buffer)
            {
                int written = HttpNativeMethods.acacia_http_get_last_error(output, buffer.Length);
                return written == required && buffer[written - 1] == 0
                    ? RuntimeReferenceGuards.StrictUtf8.GetString(buffer.AsSpan(0, written - 1))
                    : "native error detail changed during retrieval";
            }
        }
        finally
        {
            HttpNativeMethods.acacia_http_clear_error();
            ArrayPool<byte>.Shared.Return(buffer, clearArray: true);
        }
    }
}

public static class ServerHttpRuntimeBootstrap
{
    [EditorBrowsable(EditorBrowsableState.Never)]
    public static void Initialize()
    {
        HttpBackendProvider.InstallNative();
    }
}
#endif
