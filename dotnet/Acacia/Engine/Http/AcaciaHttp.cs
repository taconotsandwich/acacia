#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_HTTP
using System.Text.Json.Serialization.Metadata;

namespace Acacia.Engine.Http;

public static partial class AcaciaHttp
{
    private static readonly object ConfigurationGate = new();
    private static readonly HttpClientState InitialState = new(new HttpClient(), new AcaciaHttpOptions(), null);
    private static HttpClientState _hostState = InitialState;
    private static HttpClientState _state = InitialState;
    private static readonly object PlayOperationGate = new();
    private static CancellationTokenSource? _playLifetime;
    private static readonly List<CancellationTokenSource> RetiredPlayLifetimes = new();
    private static int _activeOperations;
    private static int _activePublications;
    private static long _operationEpoch = 0;
    private static bool _playGenerationActive;
    private static bool _playClosing;
    private static TimeSpan _playExitDrainTimeout = TimeSpan.FromSeconds(5);
    private static Action? _beforeCompletionPublicationForTests;

    internal static bool CanBeginPlayGeneration
    {
        get
        {
            lock (PlayOperationGate)
                return !_playGenerationActive && _activeOperations == 0 && _activePublications == 0;
        }
    }

    internal static void BeginPlayGeneration()
    {
        CancellationTokenSource? previousLifetime;
        CancellationTokenSource[]? retired;
        lock (PlayOperationGate)
        {
            if (_playGenerationActive || _activeOperations != 0 || _activePublications != 0)
            {
                throw new InvalidOperationException(
                    "Outbound HTTP operations must be idle before managed play begins."
                );
            }
            previousLifetime = _playLifetime;
            retired = RetiredPlayLifetimes.Count > 0 ? RetiredPlayLifetimes.ToArray() : null;
            RetiredPlayLifetimes.Clear();
            _playLifetime = new CancellationTokenSource();
            _playGenerationActive = true;
            _playClosing = false;
        }
        previousLifetime?.Dispose();
        if (retired is not null)
        {
            foreach (CancellationTokenSource old in retired)
                old.Dispose();
        }
    }

    internal static void ResumePlayGeneration()
    {
        lock (PlayOperationGate)
        {
            if (!_playGenerationActive)
                return;
            if (_playLifetime is { IsCancellationRequested: true })
            {
                RetiredPlayLifetimes.Add(_playLifetime);
                _playLifetime = new CancellationTokenSource();
            }
            _playClosing = false;
        }
    }

    internal static bool QuiesceForPlayExit()
    {
        CancellationTokenSource? lifetime;
#if !ACACIA_BROWSER
        TimeSpan drainTimeout;
#endif
        lock (PlayOperationGate)
        {
            _playClosing = true;
            lifetime = _playLifetime;
#if ACACIA_BROWSER
            _operationEpoch = unchecked(_operationEpoch + 1);
            _activeOperations = 0;
            _activePublications = 0;
            Monitor.PulseAll(PlayOperationGate);
#else
            drainTimeout = _playExitDrainTimeout;
#endif
        }

        bool succeeded = true;
        try
        {
            lifetime?.Cancel();
        }
        catch
        {
            succeeded = false;
        }

#if !ACACIA_BROWSER
        long deadline = System.Environment.TickCount64 + (long)drainTimeout.TotalMilliseconds;
        lock (PlayOperationGate)
        {
            while (_activeOperations != 0)
            {
                long remaining = deadline - System.Environment.TickCount64;
                if (remaining <= 0)
                    return false;
                Monitor.Wait(PlayOperationGate, TimeSpan.FromMilliseconds(remaining));
            }
        }
#endif
        return succeeded;
    }

    internal static bool ResetForPlayExit()
    {
        CancellationTokenSource? lifetime;
        CancellationTokenSource[]? retired;
        lock (PlayOperationGate)
        {
            if (_activeOperations != 0 || _activePublications != 0)
                return false;
            lifetime = _playLifetime;
            _playLifetime = null;
            retired = RetiredPlayLifetimes.Count > 0 ? RetiredPlayLifetimes.ToArray() : null;
            RetiredPlayLifetimes.Clear();
            _playGenerationActive = false;
            _playClosing = false;
        }
        lifetime?.Dispose();
        if (retired is not null)
        {
            foreach (CancellationTokenSource old in retired)
                old.Dispose();
        }
        return true;
    }

    internal static Action? BeforeCompletionPublicationForTests
    {
        get => Volatile.Read(ref _beforeCompletionPublicationForTests);
        set => Volatile.Write(ref _beforeCompletionPublicationForTests, value);
    }

    internal static int ActiveOperationCountForTests
    {
        get
        {
            lock (PlayOperationGate)
                return _activeOperations;
        }
    }

    internal static TimeSpan PlayExitDrainTimeoutForTests
    {
        get
        {
            lock (PlayOperationGate)
                return _playExitDrainTimeout;
        }
        set
        {
            if (value <= TimeSpan.Zero)
                throw new ArgumentOutOfRangeException(nameof(value));
            lock (PlayOperationGate)
                _playExitDrainTimeout = value;
        }
    }

    public static AcaciaHttpOptions DefaultOptions
    {
        get
        {
            using IDisposable admission = ManagedServiceStartGate.Enter();
            return Volatile.Read(ref _state).Options;
        }
        set
        {
            ArgumentNullException.ThrowIfNull(value);
            value.Validate();
            ConfigureForCurrentScope(client: null, options: value);
        }
    }

    public static void Configure(HttpClient client)
    {
        ArgumentNullException.ThrowIfNull(client);
        ConfigureForCurrentScope(client, options: null);
    }

    public static void Configure(HttpClient client, AcaciaHttpOptions options)
    {
        ArgumentNullException.ThrowIfNull(client);
        ArgumentNullException.ThrowIfNull(options);
        options.Validate();
        ConfigureForCurrentScope(client, options);
    }

    public static Task<HttpResponseMessage> SendAsync(
        HttpRequestMessage request,
        CancellationToken cancellationToken = default
    )
    {
        ArgumentNullException.ThrowIfNull(request);
        return TrackOutboundOperation(operation =>
            SendBoundedWorkerAsync(request, Volatile.Read(ref _state), cancellationToken, operation.GenerationToken)
        );
    }

    public static ValueTask<T?> SendAsync<T>(HttpRequestMessage request, CancellationToken cancellationToken = default)
    {
        return SendJsonAsync<T>(request, cancellationToken);
    }

    public static ValueTask<T?> SendAsync<T>(
        HttpRequestMessage request,
        JsonTypeInfo<T> responseType,
        CancellationToken cancellationToken = default
    )
    {
        ArgumentNullException.ThrowIfNull(responseType);
        return SendJsonAsync(request, responseType, cancellationToken);
    }

    public static ValueTask<T?> GetAsync<T>(string requestUri, CancellationToken cancellationToken = default)
    {
        return GetAsync<T>(CreateUri(requestUri), cancellationToken);
    }

    public static Task<HttpResponseMessage> GetAsync(
        string requestUri,
        CancellationToken cancellationToken = default
    ) => GetAsync(CreateUri(requestUri), cancellationToken);

    public static Task<HttpResponseMessage> GetAsync(Uri requestUri, CancellationToken cancellationToken = default)
    {
        ArgumentNullException.ThrowIfNull(requestUri);
        return SendOwnedRequestAsync(HttpMethod.Get, requestUri, cancellationToken);
    }

    public static ValueTask<T?> GetAsync<T>(Uri requestUri, CancellationToken cancellationToken = default)
    {
        return SendWithoutBodyAsync<T>(HttpMethod.Get, requestUri, cancellationToken);
    }

    public static ValueTask<T?> GetAsync<T>(
        string requestUri,
        JsonTypeInfo<T> responseType,
        CancellationToken cancellationToken = default
    )
    {
        return GetAsync(CreateUri(requestUri), responseType, cancellationToken);
    }

    public static ValueTask<T?> GetAsync<T>(
        Uri requestUri,
        JsonTypeInfo<T> responseType,
        CancellationToken cancellationToken = default
    )
    {
        ArgumentNullException.ThrowIfNull(responseType);
        return SendWithoutBodyAsync(HttpMethod.Get, requestUri, responseType, cancellationToken);
    }

    public static ValueTask<T?> DeleteAsync<T>(string requestUri, CancellationToken cancellationToken = default)
    {
        return DeleteAsync<T>(CreateUri(requestUri), cancellationToken);
    }

    public static Task<HttpResponseMessage> DeleteAsync(
        string requestUri,
        CancellationToken cancellationToken = default
    ) => DeleteAsync(CreateUri(requestUri), cancellationToken);

    public static Task<HttpResponseMessage> DeleteAsync(Uri requestUri, CancellationToken cancellationToken = default)
    {
        ArgumentNullException.ThrowIfNull(requestUri);
        return SendOwnedRequestAsync(HttpMethod.Delete, requestUri, cancellationToken);
    }

    public static ValueTask<T?> DeleteAsync<T>(Uri requestUri, CancellationToken cancellationToken = default)
    {
        return SendWithoutBodyAsync<T>(HttpMethod.Delete, requestUri, cancellationToken);
    }

    public static ValueTask<T?> DeleteAsync<T>(
        Uri requestUri,
        JsonTypeInfo<T> responseType,
        CancellationToken cancellationToken = default
    )
    {
        ArgumentNullException.ThrowIfNull(responseType);
        return SendWithoutBodyAsync(HttpMethod.Delete, requestUri, responseType, cancellationToken);
    }

    public static ValueTask<T?> DeleteAsync<T>(
        string requestUri,
        JsonTypeInfo<T> responseType,
        CancellationToken cancellationToken = default
    )
    {
        return DeleteAsync(CreateUri(requestUri), responseType, cancellationToken);
    }

    public static Task<HttpResponseMessage> PostAsync<TRequest>(
        string requestUri,
        TRequest body,
        CancellationToken cancellationToken = default
    )
    {
        return PostAsync(CreateUri(requestUri), body, cancellationToken);
    }

    public static Task<HttpResponseMessage> PostAsync<TRequest>(
        Uri requestUri,
        TRequest body,
        CancellationToken cancellationToken = default
    )
    {
        return SendBodyAsync(HttpMethod.Post, requestUri, body, cancellationToken);
    }

    public static Task<HttpResponseMessage> PostAsync<TRequest>(
        string requestUri,
        TRequest body,
        JsonTypeInfo<TRequest> requestType,
        CancellationToken cancellationToken = default
    )
    {
        return PostAsync(CreateUri(requestUri), body, requestType, cancellationToken);
    }

    public static Task<HttpResponseMessage> PostAsync<TRequest>(
        Uri requestUri,
        TRequest body,
        JsonTypeInfo<TRequest> requestType,
        CancellationToken cancellationToken = default
    )
    {
        ArgumentNullException.ThrowIfNull(requestType);
        return SendBodyAsync(HttpMethod.Post, requestUri, body, requestType, cancellationToken);
    }

    public static ValueTask<TResponse?> PostAsync<TRequest, TResponse>(
        string requestUri,
        TRequest body,
        CancellationToken cancellationToken = default
    )
    {
        return PostAsync<TRequest, TResponse>(CreateUri(requestUri), body, cancellationToken);
    }
}
#endif
