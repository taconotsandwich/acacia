using System.Diagnostics;
using System.Security.Cryptography;
using System.Text.Json;
using Acacia.Engine;

namespace BackendConformance;

internal static class ConformanceClientRole
{
    private const string ResultMarker = "ACACIA_BACKEND_CONFORMANCE_CLIENT ";
    private const int MaxPings = 36_000;

    internal static void RunOnOwningWorker()
    {
        int iterations = RequiredInt("ACACIA_CONFORMANCE_ITERATIONS");
        int soakSeconds = RequiredNonNegativeInt("ACACIA_CONFORMANCE_SOAK_SECONDS");
        TimeSpan timeout = TimeSpan.FromSeconds(
            Math.Min(970, checked(75L + soakSeconds)));
        var finished = new ManualResetEventSlim();
        var worker = new Thread(() =>
        {
            ClientResult result;
            try
            {
                result = Run(iterations, soakSeconds);
            }
            catch (Exception exception)
            {
                result = new ClientResult(
                    false,
                    "",
                    0,
                    false,
                    false,
                    false,
                    false,
                    false,
                    0,
                    exception.ToString());
                Environment.ExitCode = 1;
            }
            Console.WriteLine(
                ResultMarker
                + JsonSerializer.Serialize(result, ConformanceJsonContext.Default.ClientResult));
            Console.Out.Flush();
            finished.Set();
        })
        {
            IsBackground = false,
            Name = "Acacia backend conformance client",
        };
        worker.Start();
        if (!finished.Wait(timeout))
        {
            Environment.ExitCode = 1;
            throw new TimeoutException($"Conformance client exceeded {timeout}.");
        }
        worker.Join();
        Application.Quit(Environment.ExitCode);
    }

    private static ClientResult Run(int iterations, int soakSeconds)
    {
        if (iterations > MaxPings)
            throw new InvalidOperationException(
                $"ACACIA_CONFORMANCE_ITERATIONS cannot exceed {MaxPings}.");

        string baseUrl = Required("ACACIA_CONFORMANCE_HTTP_BASE");
        ulong nonce = RequiredUlong("ACACIA_CONFORMANCE_CLIENT_NONCE");
        ushort networkPort = RequiredPort("ACACIA_CONFORMANCE_NETWORK_PORT");
        string transport = Required("ACACIA_CONFORMANCE_TRANSPORT");

        TicketResponse ticket = RequestTicket(baseUrl, nonce);
        EchoResponse echo = AcaciaHttp
            .PostAsync<EchoRequest, EchoResponse>(
                $"{baseUrl}/typed/echo",
                new EchoRequest($"echo-{nonce}"))
            .AsTask()
            .GetAwaiter()
            .GetResult()
            ?? throw new InvalidOperationException("Typed echo returned no response.");
        ServiceResponse service = AcaciaHttp
            .GetAsync<ServiceResponse>($"{baseUrl}/service")
            .AsTask()
            .GetAwaiter()
            .GetResult()
            ?? throw new InvalidOperationException("Service route returned no response.");
        WorldResponse world = AcaciaHttp
            .PostAsync<TicketRequest, WorldResponse>(
                $"{baseUrl}/world/thread",
                new TicketRequest(nonce))
            .AsTask()
            .GetAwaiter()
            .GetResult()
            ?? throw new InvalidOperationException("World route returned no response.");

        bool typedHttp = echo.Value == $"echo-{nonce}";
        bool serviceInjection = service.Value == "injected-service";
        bool worldThread = world.OnWorldThread && world.ClientNonce == nonce;
        if (!typedHttp || !serviceInjection || !worldThread)
        {
            throw new InvalidOperationException(
                $"HTTP validation failed: typed={typedHttp}, service={serviceInjection}, world={worldThread}.");
        }

        (int pongs, bool broadcast, long elapsedMilliseconds) = RunPrimarySession(
            transport,
            networkPort,
            nonce,
            iterations,
            soakSeconds,
            ticket);
        TicketResponse replayTicket = RequestTicket(baseUrl, nonce);
        bool replayRejected = VerifyReplayRejected(
            transport,
            networkPort,
            nonce,
            replayTicket);
        bool succeeded = pongs >= iterations && broadcast && replayRejected;
        return new ClientResult(
            succeeded,
            ticket.Subject,
            pongs,
            typedHttp,
            serviceInjection,
            worldThread,
            broadcast,
            replayRejected,
            elapsedMilliseconds,
            succeeded ? null : "Network validation did not complete.");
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

    private static (int Pongs, bool Broadcast, long ElapsedMilliseconds) RunPrimarySession(
        string transport,
        ushort port,
        ulong nonce,
        int iterations,
        int soakSeconds,
        TicketResponse ticket)
    {
        using NetworkCredentials credentials = NetworkCredentials.JoinTicket(ticket.Ticket);
        using NetSession session = CreateSession(transport);
        var pongs = new HashSet<uint>();
        bool broadcast = false;
        NetError? connectionError = null;
        using IDisposable pongSubscription = session.OnMessage<ConformancePong>((_, pong) =>
        {
            if (pong.ClientNonce == nonce && pong.Authenticated == 1)
                pongs.Add(pong.Sequence);
        });
        using IDisposable broadcastSubscription = session.OnMessage<ConformanceBroadcast>((_, message) =>
        {
            if (message.Generation > 0)
                broadcast = true;
        });
        session.ConnectionError += (_, error) => connectionError = error;
        session.StartClient(ClientOptions(transport, port, credentials, ticket));
        PumpUntil(
            session,
            () => session.Connections.Count > 0,
            TimeSpan.FromSeconds(10),
            () => $"connect failed: {connectionError}; {session.LastErrorDetail}");

        var ready = new ConformanceReady { ClientNonce = nonce };
        session.Send(in ready, SendTarget.Server);
        TimeSpan soakDuration = TimeSpan.FromSeconds(soakSeconds);
        long pingIntervalMilliseconds = soakSeconds == 0 || iterations == MaxPings
            ? 0
            : Math.Max(
                10,
                checked(
                    ((long)soakSeconds * 1000 + (MaxPings - iterations) - 1)
                    / (MaxPings - iterations)));
        var stopwatch = Stopwatch.StartNew();
        int sent = 0;
        long nextSoakPingMilliseconds = 0;
        while (pongs.Count < iterations || stopwatch.Elapsed < soakDuration)
        {
            bool minimumPingsRemain = sent < iterations;
            bool soakPingDue = sent < MaxPings
                && stopwatch.ElapsedMilliseconds >= nextSoakPingMilliseconds;
            if (minimumPingsRemain || soakPingDue)
            {
                uint sequence = checked((uint)sent);
                var ping = new ConformancePing
                {
                    ClientNonce = nonce,
                    Sequence = sequence,
                };
                session.Send(in ping, SendTarget.Server);
                PumpUntil(
                    session,
                    () => pongs.Contains(sequence),
                    TimeSpan.FromSeconds(5),
                    () => $"pong {sequence} failed: {connectionError}; {session.LastErrorDetail}");
                sent++;
                if (sent >= iterations)
                {
                    nextSoakPingMilliseconds = checked(
                        (long)(sent - iterations + 1) * pingIntervalMilliseconds);
                }
            }
            else
            {
                session.Tick();
                Thread.Sleep(2);
            }
        }
        long elapsedMilliseconds = stopwatch.ElapsedMilliseconds;
        PumpUntil(
            session,
            () => broadcast,
            TimeSpan.FromSeconds(10),
            () => $"broadcast failed: {connectionError}; {session.LastErrorDetail}");
        session.Stop();
        return (pongs.Count, broadcast, elapsedMilliseconds);
    }

    private static bool VerifyReplayRejected(
        string transport,
        ushort port,
        ulong nonce,
        TicketResponse ticket)
    {
        using NetworkCredentials replayed = NetworkCredentials.JoinTicket(ticket.Ticket);
        using (NetSession accepted = CreateSession(transport))
        {
            NetError? acceptedError = null;
            bool authenticatedPong = false;
            using IDisposable pongSubscription = accepted.OnMessage<ConformancePong>((_, pong) =>
            {
                if (pong.ClientNonce == nonce
                    && pong.Sequence == uint.MaxValue
                    && pong.Authenticated == 1)
                {
                    authenticatedPong = true;
                }
            });
            accepted.ConnectionError += (_, error) => acceptedError = error;
            accepted.StartClient(ClientOptions(transport, port, replayed, ticket));
            PumpUntil(
                accepted,
                () => accepted.Connections.Count > 0,
                TimeSpan.FromSeconds(10),
                () => $"fresh replay ticket was not accepted: {acceptedError}; {accepted.LastErrorDetail}");
            var proof = new ConformancePing
            {
                ClientNonce = nonce,
                Sequence = uint.MaxValue,
            };
            accepted.Send(in proof, SendTarget.Server);
            PumpUntil(
                accepted,
                () => authenticatedPong,
                TimeSpan.FromSeconds(5),
                () => $"fresh replay ticket did not authenticate: {acceptedError}; {accepted.LastErrorDetail}");
            accepted.Stop();
        }

        using NetSession rejected = CreateSession(transport);
        DisconnectReason? replayReason = null;
        NetError? replayError = null;
        rejected.ClientDisconnected += (_, reason) => replayReason = reason;
        rejected.ConnectionError += (_, error) => replayError = error;
        rejected.StartClient(ClientOptions(transport, port, replayed, ticket));
        InstantWindow window = InstantWindow.Start(TimeSpan.FromSeconds(5));
        while (!window.Expired && replayReason is null)
        {
            rejected.Tick();
            if (rejected.Connections.Count > 0)
                return false;
            Thread.Sleep(2);
        }
        if (replayReason != DisconnectReason.AuthRejected)
            throw new InvalidOperationException(
                $"Replayed ticket was not explicitly rejected: reason={replayReason}, error={replayError}, detail={rejected.LastErrorDetail}.");
        return true;
    }

    private static NetSession CreateSession(string transport) => transport switch
    {
        "quic" => NetSession.CreateStandalone(),
        "websocket" => NetSession.Create(),
        _ => throw new InvalidOperationException(
            "ACACIA_CONFORMANCE_TRANSPORT must be 'quic' or 'websocket'."),
    };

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

    private static void PumpUntil(
        NetSession session,
        Func<bool> condition,
        TimeSpan timeout,
        Func<string> failure)
    {
        InstantWindow window = InstantWindow.Start(timeout);
        while (!condition())
        {
            if (window.Expired)
                throw new TimeoutException(failure());
            session.Tick();
            Thread.Sleep(2);
        }
    }

    internal static string Required(string name)
    {
        string? value = Environment.GetEnvironmentVariable(name);
        return string.IsNullOrWhiteSpace(value)
            ? throw new InvalidOperationException($"{name} is required.")
            : value;
    }

    private static int RequiredInt(string name)
    {
        string value = Required(name);
        return int.TryParse(value, out int parsed) && parsed > 0
            ? parsed
            : throw new InvalidOperationException($"{name} must be a positive integer.");
    }

    private static int RequiredNonNegativeInt(string name)
    {
        string value = Required(name);
        return int.TryParse(value, out int parsed) && parsed >= 0
            ? parsed
            : throw new InvalidOperationException($"{name} must be a non-negative integer.");
    }

    internal static ulong RequiredUlong(string name)
    {
        string value = Required(name);
        return ulong.TryParse(value, out ulong parsed) && parsed != 0
            ? parsed
            : throw new InvalidOperationException($"{name} must be a non-zero integer.");
    }

    internal static ushort RequiredPort(string name)
    {
        string value = Required(name);
        return ushort.TryParse(value, out ushort parsed) && parsed != 0
            ? parsed
            : throw new InvalidOperationException($"{name} must be a non-zero port.");
    }

    private readonly record struct InstantWindow(long Deadline)
    {
        internal bool Expired => Environment.TickCount64 >= Deadline;

        internal static InstantWindow Start(TimeSpan duration) =>
            new(checked(Environment.TickCount64 + (long)duration.TotalMilliseconds));
    }
}
