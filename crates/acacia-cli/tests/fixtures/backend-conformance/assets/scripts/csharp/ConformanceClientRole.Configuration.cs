using Acacia.Engine;
using Acacia.Engine.Networking;

namespace BackendConformance;

internal static partial class ConformanceClientRole
{
    /// <summary>The launch value of <paramref name="key"/>, or null when it is missing or blank.</summary>
    internal static string? Optional(string key) =>
        LaunchValues.TryGet(key, out string value) && !string.IsNullOrWhiteSpace(value) ? value : null;

    internal static string Required(string key) =>
        Optional(key) ?? throw new InvalidOperationException($"Launch value {key} is required.");

    internal static ulong RequiredUlong(string key)
    {
        string value = Required(key);
        return ulong.TryParse(value, out ulong parsed) && parsed != 0
            ? parsed
            : throw new InvalidOperationException($"Launch value {key} must be a non-zero integer.");
    }

    private static int RequiredInt(string key)
    {
        string value = Required(key);
        return int.TryParse(value, out int parsed) && parsed > 0
            ? parsed
            : throw new InvalidOperationException($"Launch value {key} must be a positive integer.");
    }

    private static int RequiredNonNegativeInt(string key)
    {
        string value = Required(key);
        return int.TryParse(value, out int parsed) && parsed >= 0
            ? parsed
            : throw new InvalidOperationException($"Launch value {key} must be a non-negative integer.");
    }

    private enum ClientPhase
    {
        Inactive,
        ConnectGatePending,
        PrimaryConnecting,
        PrimaryRunning,
        ReplayPreparePending,
        ReplayConnecting,
        ReplayProof,
        ReplayRestartPending,
        ReplayRejecting,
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
        s_connectGateFile = null;
        s_measure = false;
        s_baseUrl = "";
        s_subject = "";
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
