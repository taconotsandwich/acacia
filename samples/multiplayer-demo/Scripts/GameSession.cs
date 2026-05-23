// W8 multiplayer-demo: connection lifecycle owner.
//
// Exercises:
//   - Network.StartServer / StartClient / StartHost
//   - Network.ClientConnected / ClientDisconnected / ConnectionError events
//   - Network.IsServer / IsClient / IsHost / Connections snapshot
//
// In a real game this would be `AcaciaScript` with `IStart` / `IOnDestroy`;
// the headless demo runs it as a plain class invoked from `Program.Main`
// so we don't need the full World+ScriptRuntime bootstrap (see REPORT.md
// "Honest verdict" for why the engine cannot host a headless C# game
// loop today).

using System;
using System.Collections.Generic;
using Acacia.Engine;

namespace Acacia.Samples.MultiplayerDemo;

public sealed class GameSession
{
    public enum Role { Server, Client, Host }

    public Role Mode { get; }
    public ushort Port { get; }
    public string? ConnectAddress { get; }
    public bool IsActive { get; private set; }

    private readonly List<ClientId> _peers = new();
    private readonly object _lock = new();

    public IReadOnlyList<ClientId> Peers
    {
        get { lock (_lock) return _peers.ToArray(); }
    }

    public GameSession(Role mode, ushort port = 7777, string? connect = null)
    {
        Mode = mode;
        Port = port;
        ConnectAddress = connect ?? $"127.0.0.1:{port}";
    }

    /// <summary>
    /// Subscribe to lifecycle events and call the matching Start* method.
    /// Returns true if the FFI accepted the call; false (with a logged
    /// reason) if it failed -- the demo continues in managed-only mode.
    /// </summary>
    public bool Start()
    {
        Network.ClientConnected += OnClientConnected;
        Network.ClientDisconnected += OnClientDisconnected;
        Network.ConnectionError += OnConnectionError;

        try
        {
            switch (Mode)
            {
                case Role.Server:
                    Log.Info($"[GameSession] starting server on port {Port}");
                    Network.StartServer(Port);
                    break;
                case Role.Client:
                    Log.Info($"[GameSession] connecting client to {ConnectAddress}");
                    Network.StartClient(ConnectAddress!);
                    break;
                case Role.Host:
                    Log.Info($"[GameSession] starting host on port {Port}");
                    Network.StartHost();
                    break;
            }
            IsActive = true;
            Log.Info($"[GameSession] role={Mode} IsServer={Network.IsServer} " +
                     $"IsClient={Network.IsClient} IsHost={Network.IsHost}");
            return true;
        }
        catch (NetException ex)
        {
            // The most common failure here is WorldUnavailable (111) or
            // NetMissing (110): the C# managed API requires the Rust host
            // (acacia-runtime) to have installed a `Net` resource and set
            // a thread-local world pointer. A bare `dotnet run` from this
            // sample's csproj does neither. See REPORT.md API gap #2.
            Log.Warn($"[GameSession] Network.Start{Mode} failed: {ex.Error} ({ex.Message})");
            Log.Warn("[GameSession] continuing in MANAGED-ONLY mode (no wire I/O); " +
                     "the C# pipeline is still exercised but bytes never leave the process.");
            return false;
        }
    }

    public void Stop()
    {
        if (IsActive)
        {
            try { Network.Stop(); }
            catch (Exception ex) { Log.Warn($"[GameSession] Stop threw: {ex.Message}"); }
            IsActive = false;
        }
        Network.ClientConnected -= OnClientConnected;
        Network.ClientDisconnected -= OnClientDisconnected;
        Network.ConnectionError -= OnConnectionError;
        Log.Info("[GameSession] stopped");
    }

    public ClientId? FirstPeer()
    {
        lock (_lock)
            return _peers.Count > 0 ? _peers[0] : (ClientId?)null;
    }

    private void OnClientConnected(ClientId id)
    {
        lock (_lock) _peers.Add(id);
        Log.Info($"[GameSession] CONNECTED {id} (total peers={Peers.Count})");
    }

    private void OnClientDisconnected(ClientId id, DisconnectReason reason)
    {
        lock (_lock) _peers.Remove(id);
        Log.Info($"[GameSession] DISCONNECTED {id} reason={reason} (remaining peers={Peers.Count})");
    }

    private void OnConnectionError(ClientId id, NetError err)
    {
        Log.Warn($"[GameSession] CONNECTION ERROR {id} code={err}");
    }
}
