#if ACACIA_SERVER
using System.Buffers.Binary;
using System.Diagnostics;
using System.Security.Cryptography;
using Acacia.Engine.Http;
using Acacia.Engine.Networking;

namespace BackendConformance;

internal static class ConformanceServerRole
{
    private const string Audience = "acacia-backend-conformance";
    private static readonly object s_gate = new();
    private static readonly HashSet<Guid> s_authenticatedSubjects = [];
    private static readonly HashSet<ulong> s_readyClients = [];
    private static readonly List<IDisposable> s_subscriptions = [];
    private static JoinTicketSigningKey? s_signingKey;
    private static JoinTicketIssuer? s_ticketIssuer;
    private static JoinTicketAuthenticator? s_authenticator;
    private static QuicLocalDevelopmentIdentity? s_quicIdentity;
    private static HttpServerOptions? s_httpOptions;
    private static int s_active;
    private static int s_startThreadId;
    private static int s_authenticationFailures;
    private static int s_waitRequestsStarted;
    private static int s_cancelledRequests;
    private static int s_restartRequested;
    private static int s_readinessRequested;
    private static int s_broadcastSent;
    private static long s_restartRequestedAt;
    private static string s_instanceToken = "";

    internal static void Start()
    {
        if (Interlocked.Exchange(ref s_active, 1) != 0)
            throw new InvalidOperationException("The conformance server is already active.");

        Interlocked.Exchange(ref s_readinessRequested, 0);
        s_startThreadId = Environment.CurrentManagedThreadId;
        s_instanceToken = Required("ACACIA_CONFORMANCE_INSTANCE_TOKEN");
        byte[] secret = RandomNumberGenerator.GetBytes(JoinTicketSigningKey.SecretSize);
        try
        {
            s_signingKey = JoinTicketSigningKey.FromBytes(0xACAC1A01, secret);
        }
        finally
        {
            CryptographicOperations.ZeroMemory(secret);
        }

        JoinTicketSigningKey signingKey = s_signingKey
            ?? throw new InvalidOperationException("Join-ticket signing key was not initialized.");
        s_ticketIssuer = JoinTicketIssuer.Create(signingKey, Audience);
        s_authenticator = JoinTicketAuthenticator.Create(
            signingKey,
            new JoinTicketValidationOptions
            {
                Audience = Audience,
                ClockSkewSeconds = TimeSpan.FromSeconds(2),
                MaxLifetimeSeconds = TimeSpan.FromMinutes(2),
                ReplayCapacity = 1024,
            });

        ConfigureNetwork();
        ConfigureHttp();
    }

    internal static void Update()
    {
        if (Volatile.Read(ref s_active) == 0)
            return;

        if (Volatile.Read(ref s_restartRequested) != 0
            && Stopwatch.GetElapsedTime(Interlocked.Read(ref s_restartRequestedAt))
                >= TimeSpan.FromMilliseconds(250)
            && Interlocked.Exchange(ref s_restartRequested, 0) != 0)
        {
            if (ServerHttp.IsRunning)
            {
                ServerHttp.SetReady(false);
                ServerHttp.Stop();
            }
            Interlocked.Exchange(ref s_readinessRequested, 0);
            ServerHttp.Start(s_httpOptions);
        }

        if (ServerHttp.IsRunning
            && !ServerHttp.IsReady
            && Interlocked.Exchange(ref s_readinessRequested, 0) != 0)
        {
            ServerHttp.SetReady(true);
        }
    }

    internal static void Stop()
    {
        if (Interlocked.Exchange(ref s_active, 0) == 0)
            return;

        if (ServerHttp.IsRunning)
        {
            ServerHttp.SetReady(false);
            ServerHttp.Stop();
        }
        if (Network.IsServer || Network.IsClient)
            Network.Stop();

        for (int index = s_subscriptions.Count - 1; index >= 0; index--)
            s_subscriptions[index].Dispose();
        s_subscriptions.Clear();
        s_quicIdentity?.Dispose();
        s_quicIdentity = null;
        s_authenticator?.Dispose();
        s_authenticator = null;
        s_ticketIssuer?.Dispose();
        s_ticketIssuer = null;
        s_signingKey?.Dispose();
        s_signingKey = null;
    }

    private static void ConfigureNetwork()
    {
        JoinTicketAuthenticator authenticator = s_authenticator
            ?? throw new InvalidOperationException("Join-ticket authentication was not initialized.");
        ushort port = RequiredPort("ACACIA_CONFORMANCE_NETWORK_PORT");
        string transport = Required("ACACIA_CONFORMANCE_TRANSPORT");
        string host = Optional("ACACIA_CONFORMANCE_GAME_HOST", "127.0.0.1");

        string[] browserOrigins = (Environment.GetEnvironmentVariable("ACACIA_CONFORMANCE_BROWSER_ORIGINS") ?? "")
            .Split(',', StringSplitOptions.RemoveEmptyEntries);

        s_subscriptions.Add(Network.OnMessage<ConformancePing>(HandlePing));
        s_subscriptions.Add(Network.OnMessage<ConformanceReady>(HandleReady));

        switch (transport)
        {
            case "quic":
                s_quicIdentity = QuicLocalDevelopmentIdentity.Generate("localhost");
                Network.StartServer(NetworkServerOptions.Quic(
                    port,
                    s_quicIdentity.ServerIdentity,
                    authenticator,
                    host));
                break;
            case "dual":
                s_quicIdentity = QuicLocalDevelopmentIdentity.Generate("localhost");
                Network.StartServer(NetworkServerOptions.Listen(
                    authenticator,
                    NetworkListener.Quic(port, s_quicIdentity.ServerIdentity, host),
                    NetworkListener.WebSocket(port, host, "/acacia",
                        WebSocketServerSecurity.Tls(s_quicIdentity.ServerIdentity), browserOrigins)));
                break;
            case "websocket":
                Network.StartServer(NetworkServerOptions.WebSocket(
                    port,
                    authenticator,
                    host,
                    "/acacia",
                    security: WebSocketServerSecurity.LocalDevelopment(), allowedOrigins: browserOrigins));
                break;
            default:
                throw new InvalidOperationException(
                    "ACACIA_CONFORMANCE_TRANSPORT must be 'quic', 'websocket', or 'dual'.");
        }
    }

    private static void ConfigureHttp()
    {
        var service = new ConformanceService("injected-service");
        s_httpOptions = new HttpServerOptions
        {
            Required = true,
            Host = Optional("ACACIA_CONFORMANCE_HTTP_HOST", "127.0.0.1"),
            Port = RequiredPort("ACACIA_CONFORMANCE_HTTP_PORT"),
            MaxConcurrentRequests = 64,
            MaxPendingRequests = 64,
            MaxPendingBytes = 4L * 1024 * 1024,
            MaxConnections = 128,
            MaxPendingWorldRequests = 2,
            MaxWorldRequestsPerPump = 1,
            MaxWorldWorkBytesPerPump = 64 * 1024,
            MaxRequestBodyBytes = 64 * 1024,
            MaxResponseBodyBytes = 64 * 1024,
            RequestTimeout = TimeSpan.FromSeconds(5),
            ShutdownTimeout = TimeSpan.FromSeconds(3),
            Services = new ConformanceServiceProvider(service),
        };

        ServerHttp.Map("OPTIONS", "/ticket", static context => TicketCors(HttpResults.Status(204), context));
        ServerHttp.MapPost<TicketRequest>("/ticket",
            static (request, context) => TicketCors(HttpResults.Json(IssueTicket(request, context)), context));
        ServerHttp.MapPost<EchoRequest, EchoResponse>(
            "/typed/echo",
            static (request, _) => new EchoResponse(request.Value));
        ServerHttp.MapGet<ServiceResponse>(
            "/service",
            static context => new ServiceResponse(
                context.GetRequiredService<ConformanceService>().Value));
        ServerHttp.MapWorldPost<TicketRequest, WorldResponse>(
            "/world/thread",
            static (request, _) => new WorldResponse(
                Environment.CurrentManagedThreadId == s_startThreadId,
                request.ClientNonce));
        ServerHttp.MapWorldPost("/world/flood", static _ =>
        {
            Thread.Sleep(25);
            return HttpResults.Ok();
        });
        ServerHttp.MapGet("/wait", WaitForCancellationAsync);
        ServerHttp.MapGet<CancelStateResponse>(
            "/cancel-state",
            static _ => new CancelStateResponse(
                Volatile.Read(ref s_waitRequestsStarted),
                Volatile.Read(ref s_cancelledRequests)));
        ServerHttp.MapGet<StateResponse>("/state", static _ => SnapshotState());
        ServerHttp.MapPost("/control/ready", static _ =>
        {
            Interlocked.Exchange(ref s_readinessRequested, 1);
            return HttpResults.Status(202);
        });
        ServerHttp.MapPost("/control/restart", static _ =>
        {
            ulong requested = checked(ServerHttp.Status.Generation + 1);
            Interlocked.Exchange(ref s_restartRequestedAt, Stopwatch.GetTimestamp());
            Interlocked.Exchange(ref s_restartRequested, 1);
            return HttpResults.Json(new RestartResponse(requested), statusCode: 202);
        });

        ServerHttp.Start(s_httpOptions);
        ServerHttp.SetReady(false);
    }

    private static HttpResult TicketCors(HttpResult result, HttpContext context)
    {
        string allowed = Environment.GetEnvironmentVariable("ACACIA_CONFORMANCE_BROWSER_ORIGINS") ?? "";
        if (!context.Request.TryGetHeader("Origin", out var origins) || origins is null || origins.Count != 1
            || !allowed.Split(',').Contains(origins[0])) return result;
        return result.WithHeader("Access-Control-Allow-Origin", origins[0])
            .WithHeader("Vary", "Origin")
            .WithHeader("Access-Control-Allow-Methods", "POST")
            .WithHeader("Access-Control-Allow-Headers", "Content-Type");
    }

    private static TicketResponse IssueTicket(TicketRequest request, HttpContext context)
    {
        _ = context;
        JoinTicketIssuer issuer = s_ticketIssuer
            ?? throw new InvalidOperationException("Join-ticket issuer is unavailable.");
        Span<byte> claims = stackalloc byte[sizeof(ulong)];
        BinaryPrimitives.WriteUInt64LittleEndian(claims, request.ClientNonce);
        using IssuedJoinTicket ticket = issuer.Issue(
            Guid.NewGuid(),
            TimeSpan.FromSeconds(90),
            claims);
        string pinnedCertificate = s_quicIdentity is null
            ? ""
            : Convert.ToBase64String(
                s_quicIdentity.ServerIdentity.CertificateChainDer[0].Span);
        return new TicketResponse(
            ticket.ExportBase64Url(),
            ticket.Subject.ToString("D"),
            ticket.Audience,
            pinnedCertificate);
    }

    private static void HandlePing(ConnectionId client, ConformancePing ping)
    {
        bool authenticated = TryAuthenticate(client, ping.ClientNonce);
        var pong = new ConformancePong
        {
            ClientNonce = ping.ClientNonce,
            Sequence = ping.Sequence,
            Authenticated = authenticated ? (byte)1 : (byte)0,
        };
        Network.Send(in pong, client);
    }

    private static void HandleReady(ConnectionId client, ConformanceReady ready)
    {
        if (!TryAuthenticate(client, ready.ClientNonce))
            return;

        bool broadcast;
        lock (s_gate)
        {
            s_readyClients.Add(ready.ClientNonce);
            broadcast = s_readyClients.Count == 2
                && Interlocked.Exchange(ref s_broadcastSent, 1) == 0;
        }
        if (broadcast)
        {
            var message = new ConformanceBroadcast
            {
                Generation = ServerHttp.Status.Generation,
            };
            Network.Broadcast(in message);
        }
    }

    private static bool TryAuthenticate(ConnectionId client, ulong nonce)
    {
        if (!Network.TryGetAuthenticatedIdentity(client, out JoinTicketIdentity? identity)
            || identity is null
            || identity.Claims.Length != sizeof(ulong)
            || BinaryPrimitives.ReadUInt64LittleEndian(identity.Claims.Span) != nonce)
        {
            Interlocked.Increment(ref s_authenticationFailures);
            return false;
        }

        lock (s_gate)
            s_authenticatedSubjects.Add(identity.Subject);
        return true;
    }

    private static async ValueTask<HttpResult> WaitForCancellationAsync(
        HttpContext context,
        CancellationToken cancellationToken)
    {
        _ = context;
        Interlocked.Increment(ref s_waitRequestsStarted);
        try
        {
            await Task.Delay(Timeout.InfiniteTimeSpan, cancellationToken).ConfigureAwait(false);
            return HttpResults.InternalServerError("wait route completed without cancellation");
        }
        catch (OperationCanceledException) when (cancellationToken.IsCancellationRequested)
        {
            Interlocked.Increment(ref s_cancelledRequests);
            return HttpResults.Status(499);
        }
    }

    private static StateResponse SnapshotState()
    {
        int subjects;
        int readyClients;
        lock (s_gate)
        {
            subjects = s_authenticatedSubjects.Count;
            readyClients = s_readyClients.Count;
        }
        var stats = Network.Stats;
        return new StateResponse(
            s_instanceToken,
            ServerHttp.Status.Generation,
            subjects,
            readyClients,
            Volatile.Read(ref s_authenticationFailures),
            Volatile.Read(ref s_cancelledRequests),
            Network.Connections.Count,
            Network.EngineEventsDropped,
            Network.ManagedEventsDropped,
            stats.FrameDecodeErrors,
            stats.TypedDecodeErrors,
            stats.UnknownMessageIds,
            stats.TypedInboxMessagesDropped,
            stats.RawInboxMessagesDropped,
            stats.CommandBackpressure,
            stats.ConnectionsOpened,
            stats.ConnectionsClosed,
            ServerHttp.IsReady);
    }

    private static string Required(string name)
    {
        string? value = Environment.GetEnvironmentVariable(name);
        return string.IsNullOrWhiteSpace(value)
            ? throw new InvalidOperationException($"{name} is required.")
            : value;
    }

    private static string Optional(string name, string defaultValue)
    {
        string? value = Environment.GetEnvironmentVariable(name);
        return string.IsNullOrWhiteSpace(value) ? defaultValue : value;
    }

    private static ushort RequiredPort(string name)
    {
        string value = Required(name);
        return ushort.TryParse(value, out ushort port) && port != 0
            ? port
            : throw new InvalidOperationException($"{name} must be a non-zero port.");
    }

    private sealed record ConformanceService(string Value);

    private sealed class ConformanceServiceProvider(ConformanceService service) : IServiceProvider
    {
        public object? GetService(Type serviceType) =>
            serviceType == typeof(ConformanceService) ? service : null;
    }
}
#endif
