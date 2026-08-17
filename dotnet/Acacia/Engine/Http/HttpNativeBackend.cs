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

namespace Acacia.Engine.Http;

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

internal sealed partial class NativeHttpServerBackend : IHttpServerBackend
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

}
#endif
