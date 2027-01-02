#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_HTTP_SERVER
using Acacia.Engine.CompilerServices;
using System.Buffers;
using System.Net;
using System.Net.Sockets;
using System.Runtime.ExceptionServices;
using System.Text;

namespace Acacia.Engine.Http;

internal sealed partial class NativeHttpServerBackend
{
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
            uint status;
            unsafe
            {
                status = NativeMethods.acacia_http_server_request_probe((IntPtr)(&probe));
            }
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
                        status = NativeMethods.acacia_http_server_request_copy(
                            probe.Generation,
                            probe.RequestId,
                            (IntPtr)output,
                            (ulong)buffer.Length,
                            (IntPtr)(&written)
                        );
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
                        options
                    );
                    QueueDispatch(dispatcher, request, probe.Generation, probe.RequestId);
                }
                catch (Exception exception)
                    when (exception
                            is ArgumentException
                                or EncoderFallbackException
                                or DecoderFallbackException
                                or InvalidDataException
                                or OverflowException
                    )
                {
                    QueueErrorCompletion(probe.Generation, probe.RequestId, 400);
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
        ulong requestId
    )
    {
        NativeHttpRequestCancellations.Lease cancellation = _requestCancellations.Register(
            generation,
            requestId,
            _lifetime.Token
        );
        lock (_dispatchSync)
        {
            if (++_inflightDispatches == 1)
                _dispatchesDrained.Reset();
        }
        _ = CompleteDispatchAsync(dispatcher, request, generation, requestId, cancellation);
    }

    private async Task CompleteDispatchAsync(
        HttpBackendDispatcher dispatcher,
        HttpBackendRequest request,
        ulong generation,
        ulong requestId,
        NativeHttpRequestCancellations.Lease cancellation
    )
    {
        try
        {
            HttpBackendResponse response = await dispatcher(request, cancellation.Token).ConfigureAwait(false);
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
            Interlocked.CompareExchange(ref _dispatchFatal, ExceptionDispatchInfo.Capture(exception), null);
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

    private void WaitForDispatchesAndFlush(TimeSpan timeout, CancellationToken cancellationToken)
    {
        long deadline = System.Environment.TickCount64 + checked((long)Math.Ceiling(timeout.TotalMilliseconds));
        while (HasInflightDispatches())
        {
            cancellationToken.ThrowIfCancellationRequested();
            DrainAbortedRequests(MaxAbortedRequestsPerPump);
            FlushCompletions(int.MaxValue, long.MaxValue);
            long remaining = deadline - System.Environment.TickCount64;
            if (remaining <= 0)
                throw new TimeoutException("Managed HTTP requests did not drain before the shutdown deadline.");
            _dispatchesDrained.Wait(TimeSpan.FromMilliseconds(Math.Min(remaining, 2)), cancellationToken);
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
                status = NativeMethods.acacia_http_server_aborted_drain(
                    (IntPtr)output,
                    checked((ulong)capacity),
                    (IntPtr)(&written)
                );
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
                catch (Exception exception)
                    when (exception
                            is ArgumentException
                                or EncoderFallbackException
                                or DecoderFallbackException
                                or InvalidDataException
                                or OverflowException
                    )
                {
                    status = CompleteNative(
                        NativeHttpCompletion.Error(completion.Generation, completion.RequestId, 500)
                    );
                }

                if (status is StaleCompletion or NotRunning)
                {
                    HttpNativeStatus.ConsumeLastError();
                    continue;
                }
                if (status == InvalidResponse)
                {
                    HttpNativeStatus.ConsumeLastError();
                    status = CompleteNative(
                        NativeHttpCompletion.Error(completion.Generation, completion.RequestId, 500)
                    );
                }
                HttpNativeStatus.ThrowIfError(status, "acacia_http_server_complete");
            }
            finally
            {
                ReleaseCompletionBytes(completionBytes);
            }
        }
    }

    private void QueueCompletion(ulong generation, ulong requestId, HttpBackendResponse response)
    {
        long requiredBytes = NativeHttpCompletion.EstimateBytes(response);
        if (!TryReserveCompletionBytes(requiredBytes))
        {
            QueueErrorCompletion(generation, requestId, 503);
            return;
        }

        try
        {
            NativeHttpCompletion completion = NativeHttpCompletion.Create(generation, requestId, response);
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
        NativeHttpCompletion completion = NativeHttpCompletion.Error(generation, requestId, statusCode);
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
        _options = new HttpServerOptions { Host = "127.0.0.1", MaxPendingBytes = maxPendingBytes };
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
        System.Environment.TickCount64 + checked((long)Math.Ceiling(timeout.TotalMilliseconds));

    private static TimeSpan Remaining(long deadline)
    {
        long remainingMilliseconds = deadline - System.Environment.TickCount64;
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
            return NativeMethods.acacia_http_server_complete(
                completion.Generation,
                completion.RequestId,
                completion.StatusCode,
                (IntPtr)headers,
                (ulong)headerFrame.Length,
                (IntPtr)body,
                (ulong)completion.Body.Length
            );
        }
    }

    private void RefreshStats()
    {
        var native = new FfiHttpStats();
        uint status;
        unsafe
        {
            status = NativeMethods.acacia_http_server_stats((IntPtr)(&native));
        }
        HttpNativeStatus.ThrowIfError(status, "acacia_http_server_stats");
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
                ulong routeId = 0;
                fixed (byte* methodPtr = method)
                fixed (byte* patternPtr = pattern)
                {
                    HttpNativeStatus.ThrowIfError(
                        NativeMethods.acacia_http_server_register_route(
                            (IntPtr)methodPtr,
                            method.Length,
                            (IntPtr)patternPtr,
                            pattern.Length,
                            (byte)route.Execution,
                            (IntPtr)(&routeId)
                        ),
                        "acacia_http_server_register_route"
                    );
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
                        NativeMethods.acacia_http_server_start(
                            (IntPtr)bindPtr,
                            bindBytes.Length,
                            (IntPtr)(&config),
                            (IntPtr)(&info)
                        ),
                        "acacia_http_server_start"
                    );
                }
            }
            started = true;

            IPEndPoint endpoint = ReadBoundAddress()
                ?? throw new InvalidDataException("Native HTTP server returned an empty bound address.");
            return new HttpBackendBinding(endpoint.Address.ToString(), checked((ushort)endpoint.Port), info.Generation);
        }
        catch (Exception exception)
        {
            if (started)
            {
                uint stopStatus = NativeMethods.acacia_http_server_stop();
                if (stopStatus != Ok)
                    HttpNativeStatus.ConsumeLastError();
            }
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

    private static unsafe IPEndPoint? ReadBoundAddress() =>
        ReadAddress(&NativeMethods.acacia_http_server_bound_address, static status =>
            HttpNativeStatus.ThrowIfError(status, "acacia_http_server_bound_address")
        );

    /// <summary>The address the launch value <c>http.listen</c> holds, or null when the key is not set.</summary>
    internal static unsafe IPEndPoint? ReadLaunchAddress() =>
        ReadAddress(&NativeMethods.acacia_http_server_launch_address, static status =>
            HttpNativeStatus.ThrowIfEngineError(status, "acacia_http_server_launch_address")
        );

    /// <summary>
    /// Read the address an export copies out as text, or null when its length is 0. <paramref name="read"/> takes the
    /// buffer, its size and where to write the text's length.
    /// </summary>
    private static unsafe IPEndPoint? ReadAddress(
        delegate* <IntPtr, ulong, IntPtr, uint> read,
        Action<uint> throwIfError
    )
    {
        ulong required = 0;
        throwIfError(read(IntPtr.Zero, 0, (IntPtr)(&required)));
        if (required == 0)
            return null;
        if (required > 128)
            throw new InvalidDataException("Native HTTP server returned an invalid address length.");

        byte[] bytes = new byte[checked((int)required)];
        fixed (byte* output = bytes)
        {
            ulong confirmed = 0;
            throwIfError(read((IntPtr)output, (ulong)bytes.Length, (IntPtr)(&confirmed)));
            if (confirmed != required)
                throw new InvalidDataException("Native HTTP address changed during retrieval.");
        }
        try
        {
            return IPEndPoint.Parse(RuntimeReferenceGuards.StrictUtf8.GetString(bytes));
        }
        catch (FormatException exception)
        {
            throw new InvalidDataException("Native HTTP server returned an invalid address.", exception);
        }
    }

    private void ThrowIfNotStarted()
    {
        ObjectDisposedException.ThrowIf(Volatile.Read(ref _disposed) != 0, this);
        if (Volatile.Read(ref _started) == 0)
            throw new HttpServerException(HttpServerError.NotRunning, "The native HTTP server is not running.");
    }
}
#endif
