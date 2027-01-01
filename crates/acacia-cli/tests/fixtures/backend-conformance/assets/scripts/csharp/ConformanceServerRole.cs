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
    private static NetworkServerIdentity? s_quicIdentity;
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
    private static string[] s_browserOrigins = [];

    internal static void Start()
    {
        if (Interlocked.Exchange(ref s_active, 1) != 0)
            throw new InvalidOperationException("The conformance server is already active.");

        Interlocked.Exchange(ref s_readinessRequested, 0);
        s_startThreadId = Environment.CurrentManagedThreadId;
        s_instanceToken = ConformanceClientRole.Required("conformance.instance.token");
        // The ticket route answers off the world thread, where launch values cannot be read.
        s_browserOrigins = (ConformanceClientRole.Optional("net.ws.origins") ?? "")
            .Split(',', StringSplitOptions.RemoveEmptyEntries | StringSplitOptions.TrimEntries);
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
                ClockSkew = TimeSpan.FromSeconds(2),
                MaxLifetime = TimeSpan.FromMinutes(2),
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
            ServerHttp.Start(s_httpOptions!);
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
        NetworkServerOptions options = NetworkServerOptions.FromLaunch(authenticator);
        s_quicIdentity = options.Listeners
            .FirstOrDefault(static listener => listener.Identity is not null)
            ?.Identity;
        if (s_quicIdentity is not null)
        {
            // No launch key gives a WebSocket listener TLS. Beside QUIC it serves browsers from an
            // address that is not loopback, so it presents the certificate the QUIC listener has.
            options = options.WithWebSocketSecurity(WebSocketServerSecurity.Tls(s_quicIdentity));
        }

        s_subscriptions.Add(Network.OnMessage<ConformancePing>(HandlePing));
        s_subscriptions.Add(Network.OnMessage<ConformanceReady>(HandleReady));
        Network.StartServer(options);
    }

    private static void ConfigureHttp()
    {
        var service = new ConformanceService("injected-service");
        HttpServerOptions options = HttpServerOptions.FromLaunch() with
        {
            Required = true,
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

        ServerHttp.Start(options);
        ServerHttp.SetReady(false);
        HttpServerBinding binding = ServerHttp.Status.Binding
            ?? throw new InvalidOperationException("The HTTP server started without a bound address.");
        // Clients keep the address they were given, so a restart listens on the port bound here,
        // also when `http.listen` asked for any free one.
        s_httpOptions = options with { Port = binding.Port };
    }

    private static HttpResult TicketCors(HttpResult result, HttpContext context)
    {
        if (!context.Request.TryGetHeader("Origin", out var origins) || origins is null || origins.Count != 1
            || !s_browserOrigins.Contains(origins[0])) return result;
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
            : Convert.ToBase64String(s_quicIdentity.CertificateChainDer[0].Span);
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

    private sealed record ConformanceService(string Value);

    private sealed class ConformanceServiceProvider(ConformanceService service) : IServiceProvider
    {
        public object? GetService(Type serviceType) =>
            serviceType == typeof(ConformanceService) ? service : null;
    }
}
#endif
