using System.Diagnostics;
using System.Security.Cryptography;
using System.Text.Json;
using Acacia.Engine;
using Acacia.Engine.Http;
using Acacia.Engine.Networking;

namespace BackendConformance;

internal static partial class ConformanceClientRole
{
    private const string ResultMarker = "ACACIA_BACKEND_CONFORMANCE_CLIENT ";
    private const int MaxPings = 36_000;
    private static readonly HashSet<uint> s_pongs = [];
    private static IDisposable? s_pongSubscription;
    private static IDisposable? s_broadcastSubscription;
    private static NetworkCredentials? s_credentials;
    private static TicketResponse? s_replayTicket;
    private static Stopwatch? s_primaryStopwatch;
    private static ClientPhase s_phase;
    private static NetError? s_connectionError;
    private static DisconnectReason? s_disconnectReason;
    private static uint? s_pendingPing;
    private static long s_broadcastWaitStartedAt;
    private static long s_pendingPingStartedAt;
    private static long s_phaseStartedAt;
    private static long s_nextSoakPingMilliseconds;
    private static long s_pingIntervalMilliseconds;
    private static long s_primaryElapsedMilliseconds;
    private static TimeSpan s_pongTimeout = TimeSpan.FromSeconds(5);
    private static TimeSpan s_soakDuration;
    private static string? s_releaseFile;
    private static bool s_measure;
    private static string s_transport = "";
    private static string s_baseUrl = "";
    private static string s_subject = "";
    private static ushort s_networkPort;
    private static ulong s_nonce;
    private static int s_iterations;
    private static int s_primaryPongCount;
    private static int s_sent;
    private static int s_active;
    private static bool s_typedHttp;
    private static bool s_serviceInjection;
    private static bool s_worldThread;
    private static bool s_broadcast;
    private static bool s_intentionalStop;
    private static bool s_primaryTrafficComplete;
    private static bool s_waitForServerClose;
    private static bool s_replayProof;
    private static bool s_replayRejected;
    private static bool s_replayedTicketConnected;

    internal static void Start()
    {
        if (Interlocked.Exchange(ref s_active, 1) != 0)
            throw new InvalidOperationException("The conformance client is already active.");

        ResetState();
        try
        {
            s_measure = Environment.GetEnvironmentVariable("ACACIA_CONFORMANCE_MEASURE") == "1";
            s_releaseFile = Environment.GetEnvironmentVariable("ACACIA_CONFORMANCE_RELEASE_FILE");
            if (string.IsNullOrWhiteSpace(s_releaseFile)) s_releaseFile = null;
            s_pongTimeout = ReadPongTimeout();
            s_waitForServerClose = Environment.GetEnvironmentVariable(
                "ACACIA_CONFORMANCE_WAIT_FOR_SERVER_CLOSE") == "1";
            s_iterations = RequiredInt("ACACIA_CONFORMANCE_ITERATIONS");
            if (s_iterations > MaxPings)
            {
                throw new InvalidOperationException(
                    $"ACACIA_CONFORMANCE_ITERATIONS cannot exceed {MaxPings}.");
            }

            int soakSeconds = RequiredNonNegativeInt("ACACIA_CONFORMANCE_SOAK_SECONDS");
            s_soakDuration = TimeSpan.FromSeconds(soakSeconds);
            s_pingIntervalMilliseconds = soakSeconds == 0 || s_iterations == MaxPings
                ? 0
                : Math.Max(
                    10,
                    checked(
                        ((long)soakSeconds * 1000 + (MaxPings - s_iterations) - 1)
                        / (MaxPings - s_iterations)));
            s_baseUrl = Required("ACACIA_CONFORMANCE_HTTP_BASE");
            s_nonce = RequiredUlong("ACACIA_CONFORMANCE_CLIENT_NONCE");
            s_networkPort = RequiredPort("ACACIA_CONFORMANCE_NETWORK_PORT");
            s_transport = Required("ACACIA_CONFORMANCE_TRANSPORT");

            TicketResponse ticket = RequestTicket(s_baseUrl, s_nonce);
            s_subject = ticket.Subject;
            EchoResponse echo = AcaciaHttp
                .PostAsync<EchoRequest, EchoResponse>(
                    $"{s_baseUrl}/typed/echo",
                    new EchoRequest($"echo-{s_nonce}"))
                .AsTask()
                .GetAwaiter()
                .GetResult()
                ?? throw new InvalidOperationException("Typed echo returned no response.");
            ServiceResponse service = AcaciaHttp
                .GetAsync<ServiceResponse>($"{s_baseUrl}/service")
                .AsTask()
                .GetAwaiter()
                .GetResult()
                ?? throw new InvalidOperationException("Service route returned no response.");
            WorldResponse world = AcaciaHttp
                .PostAsync<TicketRequest, WorldResponse>(
                    $"{s_baseUrl}/world/thread",
                    new TicketRequest(s_nonce))
                .AsTask()
                .GetAwaiter()
                .GetResult()
                ?? throw new InvalidOperationException("World route returned no response.");

            s_typedHttp = echo.Value == $"echo-{s_nonce}";
            s_serviceInjection = service.Value == "injected-service";
            s_worldThread = world.OnWorldThread && world.ClientNonce == s_nonce;
            if (!s_typedHttp || !s_serviceInjection || !s_worldThread)
            {
                throw new InvalidOperationException(
                    $"HTTP validation failed: typed={s_typedHttp}, service={s_serviceInjection}, world={s_worldThread}.");
            }

            s_pongSubscription = Network.OnMessage<ConformancePong>(OnPong);
            s_broadcastSubscription = Network.OnMessage<ConformanceBroadcast>(OnBroadcast);
            Network.ClientConnected += OnConnected;
            Network.ClientDisconnected += OnDisconnected;
            Network.ConnectionError += OnConnectionError;
            s_credentials = NetworkCredentials.JoinTicket(ticket.Ticket);
            StartClient(ticket, ClientPhase.PrimaryConnecting);
        }
        catch (Exception exception)
        {
            Complete(exception.ToString());
        }
    }

    internal static void Update()
    {
        if (Volatile.Read(ref s_active) == 0)
            return;

        try
        {
            switch (s_phase)
            {
                case ClientPhase.PrimaryConnecting:
                    UpdatePrimaryConnecting();
                    break;
                case ClientPhase.PrimaryRunning:
                    UpdatePrimaryRunning();
                    break;
                case ClientPhase.ReplayPreparePending:
                    UpdateReplayPreparePending();
                    break;
                case ClientPhase.ReplayConnecting:
                    UpdateReplayConnecting();
                    break;
                case ClientPhase.ReplayProof:
                    UpdateReplayProof();
                    break;
                case ClientPhase.ReplayRestartPending:
                    UpdateReplayRestartPending();
                    break;
                case ClientPhase.ReplayRejecting:
                    UpdateReplayRejecting();
                    break;
                case ClientPhase.Inactive:
                    break;
                default:
                    throw new InvalidOperationException($"Unknown client phase {s_phase}.");
            }
        }
        catch (Exception exception)
        {
            Complete(exception.ToString());
        }
    }

    internal static void Stop()
    {
        if (Interlocked.Exchange(ref s_active, 0) == 0)
            return;
        try
        {
            s_intentionalStop = true;
            Network.Stop();
        }
        finally
        {
            Cleanup();
        }
    }

    internal static TicketResponse RequestTicket(string baseUrl, ulong nonce) =>
        AcaciaHttp
            .PostAsync<TicketRequest, TicketResponse>(
                $"{baseUrl}/ticket",
                new TicketRequest(nonce))
            .AsTask()
            .GetAwaiter()
            .GetResult()
            ?? throw new InvalidOperationException("Ticket route returned no response.");

    internal static NetworkClientOptions ClientOptions(
        string transport,
        ushort port,
        NetworkCredentials credentials,
        TicketResponse ticket)
    {
        switch (transport)
        {
            case "quic":
                byte[] certificate = Convert.FromBase64String(ticket.PinnedCertificate);
                try
                {
                    return NetworkClientOptions.Quic(
                        NetworkEndpoint.Quic("127.0.0.1", port),
                        QuicClientTrust.PinnedCertificate("localhost", certificate),
                        credentials);
                }
                finally
                {
                    CryptographicOperations.ZeroMemory(certificate);
                }
            case "websocket":
                return NetworkClientOptions.WebSocket(
                    NetworkEndpoint.WebSocket("127.0.0.1", port, "/acacia"),
                    credentials,
                    NetworkCredentialTransportPolicy.AllowUnencryptedLocalDevelopment);
            default:
                throw new InvalidOperationException(
                    "ACACIA_CONFORMANCE_TRANSPORT must be 'quic' or 'websocket'.");
        }
    }

    private static void UpdatePrimaryConnecting()
    {
        ThrowIfConnectionFailed("primary connection");
        if (Network.Connections.Count == 0)
        {
            ThrowIfPhaseExpired(TimeSpan.FromSeconds(10), "Primary connection timed out.");
            return;
        }

        var ready = new ConformanceReady { ClientNonce = s_nonce };
        Network.Send(in ready, SendTarget.Server);
        s_primaryStopwatch = Stopwatch.StartNew();
        s_phase = ClientPhase.PrimaryRunning;
        s_phaseStartedAt = Stopwatch.GetTimestamp();
        UpdatePrimaryRunning();
    }

    private static void UpdatePrimaryRunning()
    {
        ThrowIfConnectionFailed("primary session");
        Stopwatch stopwatch = s_primaryStopwatch
            ?? throw new InvalidOperationException("Primary stopwatch is unavailable.");

        if (s_waitForServerClose)
        {
            ThrowIfPhaseExpired(TimeSpan.FromSeconds(20), "Server did not close the connection.");
            return;
        }

        if (s_pendingPing is uint pending)
        {
            if (s_pongs.Contains(pending))
            {
                s_pendingPing = null;
            }
            else if (Stopwatch.GetElapsedTime(s_pendingPingStartedAt) >= s_pongTimeout)
            {
                throw new TimeoutException(
                    $"Pong {pending} timed out: {s_connectionError}; {Network.LastErrorDetail}");
            }
        }

        bool minimumPingsComplete = s_pongs.Count >= s_iterations;
        bool soakComplete = s_releaseFile is string releaseFile
            ? File.Exists(releaseFile)
            : s_soakDuration == TimeSpan.Zero || stopwatch.Elapsed >= s_soakDuration;
        if (minimumPingsComplete && soakComplete && s_pendingPing is null)
        {
            if (!s_primaryTrafficComplete)
            {
                s_primaryTrafficComplete = true;
                s_primaryPongCount = s_pongs.Count;
                s_primaryElapsedMilliseconds = s_measure ? stopwatch.ElapsedMilliseconds : 0;
                s_broadcastWaitStartedAt = Stopwatch.GetTimestamp();
            }
            if (!s_broadcast)
            {
                if (Stopwatch.GetElapsedTime(s_broadcastWaitStartedAt)
                    >= TimeSpan.FromSeconds(10))
                {
                    throw new TimeoutException(
                        $"Broadcast timed out: {s_connectionError}; {Network.LastErrorDetail}");
                }
                return;
            }

            BeginReplayValidation();
            return;
        }

        if (s_pendingPing is not null)
            return;

        bool minimumPingsRemain = s_sent < s_iterations;
        bool soakPingDue = !minimumPingsRemain && s_sent < MaxPings
            && (s_releaseFile is not null || stopwatch.ElapsedMilliseconds >= s_nextSoakPingMilliseconds);
        if (!minimumPingsRemain && !soakPingDue)
            return;

        uint sequence = checked((uint)s_sent);
        var ping = new ConformancePing
        {
            ClientNonce = s_nonce,
            Sequence = sequence,
        };
        Network.Send(in ping, SendTarget.Server);
        s_pendingPing = sequence;
        s_pendingPingStartedAt = Stopwatch.GetTimestamp();
        s_sent++;
        if (s_sent >= s_iterations)
        {
            s_nextSoakPingMilliseconds = checked(
                (long)(s_sent - s_iterations + 1) * s_pingIntervalMilliseconds);
        }
    }

    private static void BeginReplayValidation()
    {
        StopFacade();
        s_credentials?.Dispose();
        s_credentials = null;
        s_phase = ClientPhase.ReplayPreparePending;
        s_phaseStartedAt = Stopwatch.GetTimestamp();
    }

    private static void UpdateReplayPreparePending()
    {
        if (Network.IsClient
            || Network.IsServer
            || Network.IsHost
            || Network.Connections.Count != 0)
        {
            ThrowIfPhaseExpired(
                TimeSpan.FromSeconds(5),
                "Primary session did not stop before replay validation.");
            return;
        }

        s_replayTicket = RequestTicket(s_baseUrl, s_nonce);
        s_credentials = NetworkCredentials.JoinTicket(s_replayTicket.Ticket);
        StartClient(s_replayTicket, ClientPhase.ReplayConnecting);
    }

    private static void UpdateReplayConnecting()
    {
        ThrowIfConnectionFailed("fresh replay-ticket connection");
        if (Network.Connections.Count == 0)
        {
            ThrowIfPhaseExpired(
                TimeSpan.FromSeconds(10),
                "Fresh replay ticket was not accepted.");
            return;
        }

        var proof = new ConformancePing
        {
            ClientNonce = s_nonce,
            Sequence = uint.MaxValue,
        };
        Network.Send(in proof, SendTarget.Server);
        s_phase = ClientPhase.ReplayProof;
        s_phaseStartedAt = Stopwatch.GetTimestamp();
    }

    private static void UpdateReplayProof()
    {
        ThrowIfConnectionFailed("fresh replay-ticket proof");
        if (!s_replayProof)
        {
            ThrowIfPhaseExpired(
                TimeSpan.FromSeconds(5),
                "Fresh replay ticket did not authenticate.");
            return;
        }

        StopFacade();
        s_phase = ClientPhase.ReplayRestartPending;
        s_phaseStartedAt = Stopwatch.GetTimestamp();
    }

    private static void UpdateReplayRestartPending()
    {
        if (Network.IsClient
            || Network.IsServer
            || Network.IsHost
            || Network.Connections.Count != 0)
        {
            ThrowIfPhaseExpired(
                TimeSpan.FromSeconds(5),
                "Fresh replay-ticket session did not stop.");
            return;
        }

        TicketResponse ticket = s_replayTicket
            ?? throw new InvalidOperationException("Replay ticket is unavailable.");
        StartClient(ticket, ClientPhase.ReplayRejecting);
    }

    private static void UpdateReplayRejecting()
    {
        if (s_replayedTicketConnected)
            throw new InvalidOperationException("A consumed join ticket published a connection.");
        if (Network.Connections.Count > 0)
            throw new InvalidOperationException("A consumed join ticket was accepted.");

        if (s_disconnectReason is DisconnectReason reason)
        {
            if (reason != DisconnectReason.AuthRejected)
            {
                throw new InvalidOperationException(
                    $"Consumed join ticket was rejected with {reason}, not AuthRejected.");
            }
            s_replayRejected = true;
            Complete(null);
            return;
        }

        ThrowIfPhaseExpired(
            TimeSpan.FromSeconds(5),
            $"Consumed join ticket was not explicitly rejected: error={s_connectionError}; detail={Network.LastErrorDetail}.");
    }

    private static void StartClient(TicketResponse ticket, ClientPhase phase)
    {
        NetworkCredentials credentials = s_credentials
            ?? throw new InvalidOperationException("Network credentials are unavailable.");
        s_connectionError = null;
        s_disconnectReason = null;
        s_intentionalStop = false;
        Network.StartClient(ClientOptions(s_transport, s_networkPort, credentials, ticket));
        s_phase = phase;
        s_phaseStartedAt = Stopwatch.GetTimestamp();
    }

    private static void ThrowIfConnectionFailed(string operation)
    {
        if (s_connectionError is NetError error)
        {
            throw new InvalidOperationException(
                $"{operation} failed: {error}; {Network.LastErrorDetail}");
        }
        if (s_disconnectReason is DisconnectReason reason)
            throw new InvalidOperationException($"{operation} disconnected: {reason}.");
    }

    private static void ThrowIfPhaseExpired(TimeSpan timeout, string message)
    {
        if (Stopwatch.GetElapsedTime(s_phaseStartedAt) >= timeout)
            throw new TimeoutException(message);
    }

    private static TimeSpan ReadPongTimeout()
    {
        string? value = Environment.GetEnvironmentVariable(
            "ACACIA_CONFORMANCE_CLIENT_PONG_TIMEOUT_SECONDS");
        return int.TryParse(value, out int seconds) && seconds > 0
            ? TimeSpan.FromSeconds(seconds)
            : TimeSpan.FromSeconds(5);
    }

    private static void StopFacade()
    {
        s_intentionalStop = true;
        Network.Stop();
        if (Network.IsClient
            || Network.IsServer
            || Network.IsHost
            || Network.Connections.Count != 0)
        {
            throw new InvalidOperationException("The runtime-owned Network facade did not stop.");
        }
    }

    private static void OnPong(ClientId client, ConformancePong pong)
    {
        _ = client;
        if (pong.ClientNonce != s_nonce || pong.Authenticated != 1)
            return;
        if (pong.Sequence == uint.MaxValue)
            s_replayProof = true;
        else
            s_pongs.Add(pong.Sequence);
    }

    private static void OnBroadcast(ClientId client, ConformanceBroadcast message)
    {
        _ = client;
        if (message.Generation > 0)
            s_broadcast = true;
    }

    private static void OnConnected(ClientId client)
    {
        _ = client;
        if (s_phase == ClientPhase.ReplayRejecting)
            s_replayedTicketConnected = true;
    }

    private static void OnDisconnected(ClientId client, DisconnectReason reason)
    {
        _ = client;
        if (!s_intentionalStop)
            s_disconnectReason = reason;
    }

    private static void OnConnectionError(ClientId client, NetError error)
    {
        _ = client;
        if (!s_intentionalStop)
            s_connectionError = error;
    }

    private static void Complete(string? error)
    {
        if (Interlocked.Exchange(ref s_active, 0) == 0)
            return;

        string? finalError = error;
        bool stopped = false;
        try
        {
            s_intentionalStop = true;
            Network.Stop();
            stopped = !Network.IsClient
                && !Network.IsServer
                && !Network.IsHost
                && Network.Connections.Count == 0;
        }
        catch (Exception stopException)
        {
            finalError ??= $"Runtime-owned Network stop failed: {stopException}";
        }

        bool succeeded = finalError is null
            && s_typedHttp
            && s_serviceInjection
            && s_worldThread
            && s_primaryPongCount >= s_iterations
            && s_broadcast
            && s_replayRejected
            && stopped;
        if (s_measure && s_primaryElapsedMilliseconds == 0 && s_primaryStopwatch is not null)
            s_primaryElapsedMilliseconds = s_primaryStopwatch.ElapsedMilliseconds;
        Cleanup();
        var result = new ClientResult(
            succeeded,
            s_subject,
            s_primaryPongCount,
            s_typedHttp,
            s_serviceInjection,
            s_worldThread,
            s_broadcast,
            s_replayRejected,
            s_primaryElapsedMilliseconds,
            succeeded ? null : finalError ?? "Network validation did not complete.");
        Console.WriteLine(
            ResultMarker
            + JsonSerializer.Serialize(
                result,
                ConformanceJsonContext.Default.ClientResult));
        Console.Out.Flush();
        Application.Quit(succeeded ? 0 : 1);
    }

    private static void Cleanup()
    {
        Network.ClientConnected -= OnConnected;
        Network.ClientDisconnected -= OnDisconnected;
        Network.ConnectionError -= OnConnectionError;
        s_pongSubscription?.Dispose();
        s_pongSubscription = null;
        s_broadcastSubscription?.Dispose();
        s_broadcastSubscription = null;
        s_credentials?.Dispose();
        s_credentials = null;
        s_replayTicket = null;
        s_primaryStopwatch = null;
        s_phase = ClientPhase.Inactive;
    }

    private static void ResetState()
    {
        s_pongs.Clear();
        s_phase = ClientPhase.Inactive;
        s_connectionError = null;
        s_disconnectReason = null;
        s_pendingPing = null;
        s_broadcastWaitStartedAt = 0;
        s_pendingPingStartedAt = 0;
        s_phaseStartedAt = 0;
        s_nextSoakPingMilliseconds = 0;
        s_primaryElapsedMilliseconds = 0;
        s_releaseFile = null;
        s_measure = false;
        s_transport = "";
        s_baseUrl = "";
        s_subject = "";
        s_networkPort = 0;
        s_nonce = 0;
        s_iterations = 0;
        s_primaryPongCount = 0;
        s_sent = 0;
        s_typedHttp = false;
        s_serviceInjection = false;
        s_worldThread = false;
        s_broadcast = false;
        s_intentionalStop = false;
        s_primaryTrafficComplete = false;
        s_waitForServerClose = false;
        s_replayProof = false;
        s_replayRejected = false;
        s_replayedTicketConnected = false;
        s_soakDuration = TimeSpan.Zero;
        s_pingIntervalMilliseconds = 0;
    }

}
