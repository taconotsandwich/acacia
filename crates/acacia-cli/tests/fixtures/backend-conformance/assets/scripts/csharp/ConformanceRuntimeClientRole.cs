using System.Diagnostics;
using System.Text.Json;
using Acacia.Engine;
using Acacia.Engine.Networking;

namespace BackendConformance;

internal static class ConformanceRuntimeClientRole
{
    private const string ResultMarker = "ACACIA_BACKEND_CONFORMANCE_RUNTIME_CLIENT ";
    private const uint ProbeSequence = 0xFACADE01;
    private static IDisposable? s_pongSubscription;
    private static NetworkCredentials? s_credentials;
    private static Stopwatch? s_stopwatch;
    private static ulong s_nonce;
    private static int s_active;
    private static int s_updates;
    private static bool s_probeSent;
    private static bool s_clientRoleObserved;
    private static bool s_authenticatedPong;
    private static TimeSpan s_hold;
    private static string? s_error;

    internal static void Start()
    {
        if (Interlocked.Exchange(ref s_active, 1) != 0)
            throw new InvalidOperationException("The runtime client probe is already active.");

        s_hold = TimeSpan.FromMilliseconds(int.Parse(
            Environment.GetEnvironmentVariable("ACACIA_CONFORMANCE_CLIENT_HOLD_MS") ?? "0"));
        if (s_hold < TimeSpan.Zero || s_hold > TimeSpan.FromSeconds(90))
            throw new InvalidOperationException("Client hold must be between 0 and 90000 milliseconds.");
        s_updates = 0;
        s_probeSent = false;
        s_clientRoleObserved = false;
        s_authenticatedPong = false;
        s_error = null;
        try
        {
            string baseUrl = ConformanceClientRole.Required("ACACIA_CONFORMANCE_HTTP_BASE");
            string transport = ConformanceClientRole.Required("ACACIA_CONFORMANCE_TRANSPORT");
            ushort port = ConformanceClientRole.RequiredPort("ACACIA_CONFORMANCE_NETWORK_PORT");
            s_nonce = ConformanceClientRole.RequiredUlong("ACACIA_CONFORMANCE_CLIENT_NONCE");
            TicketResponse ticket = ConformanceClientRole.RequestTicket(baseUrl, s_nonce);
            NetworkCredentials credentials = NetworkCredentials.JoinTicket(ticket.Ticket);
            s_credentials = credentials;
            s_pongSubscription = Network.OnMessage<ConformancePong>(OnPong);
            Network.ClientDisconnected += OnDisconnected;
            Network.ConnectionError += OnConnectionError;
            s_stopwatch = Stopwatch.StartNew();
            Network.StartClient(
                ConformanceClientRole.ClientOptions(
                    transport,
                    port,
                    credentials,
                    ticket));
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
            s_updates++;
            if (s_error is not null)
                throw new InvalidOperationException(s_error);
            if (s_stopwatch?.Elapsed >= s_hold + TimeSpan.FromSeconds(15))
            {
                throw new TimeoutException(
                    $"Runtime-owned Network probe timed out: {Network.LastErrorDetail}");
            }
            if (!s_probeSent && Network.Connections.Count > 0)
            {
                s_clientRoleObserved = Network.IsClient
                    && !Network.IsServer
                    && !Network.IsHost
                    && Network.LocalClientId.IsValid;
                if (!s_clientRoleObserved)
                {
                    throw new InvalidOperationException(
                        "Runtime-owned Network connection did not publish client role state.");
                }
                var ping = new ConformancePing
                {
                    ClientNonce = s_nonce,
                    Sequence = ProbeSequence,
                };
                Network.Send(in ping, SendTarget.Server);
                s_probeSent = true;
            }
            if (s_authenticatedPong && s_stopwatch?.Elapsed >= s_hold)
                Complete(null);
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
            Network.Stop();
        }
        finally
        {
            Cleanup();
        }
    }

    private static void OnPong(ConnectionId client, ConformancePong pong)
    {
        _ = client;
        if (pong.ClientNonce == s_nonce
            && pong.Sequence == ProbeSequence
            && pong.Authenticated == 1)
        {
            s_authenticatedPong = true;
        }
    }

    private static void OnDisconnected(ConnectionId client, DisconnectReason reason)
    {
        s_error = $"Runtime-owned Network client {client} disconnected before proof: {reason}.";
    }

    private static void OnConnectionError(ConnectionId client, NetError error)
    {
        s_error = $"Runtime-owned Network client {client} failed: {error}; {Network.LastErrorDetail}";
    }

    private static void Complete(string? error)
    {
        if (Interlocked.Exchange(ref s_active, 0) == 0)
            return;

        string? finalError = error;
        bool stopSucceeded = false;
        try
        {
            Network.Stop();
            stopSucceeded = true;
        }
        catch (Exception stopException)
        {
            finalError ??= $"Runtime-owned Network stop failed: {stopException}";
        }

        bool stopped = stopSucceeded
            && !Network.IsClient
            && !Network.IsServer
            && !Network.IsHost
            && Network.Connections.Count == 0;
        bool succeeded = finalError is null
            && s_updates > 0
            && s_probeSent
            && s_clientRoleObserved
            && s_authenticatedPong
            && stopped;
        Cleanup();
        var result = new RuntimeClientResult(
            succeeded,
            s_updates > 0,
            s_clientRoleObserved,
            s_authenticatedPong,
            stopped,
            finalError);
        Console.WriteLine(
            ResultMarker
            + JsonSerializer.Serialize(
                result,
                ConformanceJsonContext.Default.RuntimeClientResult));
        Console.Out.Flush();
        Application.Quit(succeeded ? 0 : 1);
    }

    private static void Cleanup()
    {
        Network.ClientDisconnected -= OnDisconnected;
        Network.ConnectionError -= OnConnectionError;
        s_pongSubscription?.Dispose();
        s_pongSubscription = null;
        s_credentials?.Dispose();
        s_credentials = null;
        s_stopwatch = null;
    }
}
