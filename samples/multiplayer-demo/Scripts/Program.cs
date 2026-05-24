// W8 multiplayer-demo: process entry point.
//
// CLI:
//   dotnet run -- --server [--port 7777]
//   dotnet run -- --client localhost:7777
//   dotnet run -- --host  [--port 7777]      (rare: server + local client)
//
// The demo wires GameSession + PlayerState + Combat + PlayerController +
// Spawner + ChatSystem together for ~30 seconds, pumping the network
// every ~33ms via the public ScriptBridge.InvokeSwapEvents() entry point
// (the same path the engine's per-frame swap takes -- see
// dotnet/Acacia/Engine/ScriptBridge.cs line 305).
//
// The demo does NOT host a Rust App, so the FFI calls that need a world
// pointer (acacia_net_listen / acacia_net_connect / acacia_net_send_bytes)
// will return WorldUnavailable. The GameSession.Start() path catches the
// resulting NetException, flips to MANAGED-ONLY mode, and the rest of
// the demo still exercises every public C# API exhaustively (encoders
// run, dispatch tables populate, side restrictions resolve, etc.).
// REPORT.md "API gaps" #1 covers this in detail.

using System;
using System.Numerics;
using System.Threading;
using Acacia.Engine;
using Acacia.Samples.MultiplayerDemo;

namespace Acacia.Samples.MultiplayerDemo;

internal static class Program
{
    public const int TickHz = 30;
    public const int TickMs = 1000 / TickHz;
    public const int SessionSeconds = 30;

    public static int Main(string[] args)
    {
        var cfg = ParseArgs(args);
        if (cfg == null) return PrintUsage();

        Log.Role = cfg.Role switch
        {
            GameSession.Role.Server => "server",
            GameSession.Role.Client => "client",
            GameSession.Role.Host   => "host",
            _ => "demo",
        };

        Banner(cfg);
        DumpGeneratedSurface();
        NetCodecBridge.DiagnoseCodecGap();

        var session = new GameSession(cfg.Role, cfg.Port, cfg.ConnectAddress);
        bool wireUp = session.Start();

        var playerState = new PlayerState { Name = Log.Role };
        var combat = new Combat();
        combat.Bind(playerState);
        var controller = new PlayerController();
        controller.Bind(playerState);
        // Headless: the demo never gets a real ClientId so IsOwner stays
        // false. Force the prediction lane on so the loop emits intents.
        controller.ForceLocalOwner = cfg.Role != GameSession.Role.Server;

        Spawner? spawner = cfg.Role == GameSession.Role.Server || cfg.Role == GameSession.Role.Host
            ? new Spawner()
            : null;

        var chat = new ChatSystem();
        if (wireUp) chat.Start();

        // Mock the "this player owns this PlayerState" flag. On a real
        // session the source generator emits IsOwner == true on the
        // local-client side once the engine knows the local connection id;
        // until then we lean on NetworkIdentity.IsOwner which returns true
        // when Network.IsServer is set and Owner == None. The setter on
        // NetworkId is `internal` (see AcaciaNet.cs:241), so the sample
        // cannot synthesise a fake NetworkId -- that's REPORT.md API gap #4.

        ulong serverFireSeq = 0;
        ulong clientFireSeq = 0;

        var deadline = DateTime.UtcNow.AddSeconds(SessionSeconds);
        int tick = 0;
        var sw = System.Diagnostics.Stopwatch.StartNew();
        long lastTickMs = 0;

        while (DateTime.UtcNow < deadline)
        {
            long nowMs = sw.ElapsedMilliseconds;
            float dt = Math.Max(0.001f, (nowMs - lastTickMs) / 1000f);
            lastTickMs = nowMs;
            tick++;

            // 1. Pump network events / inboxes. The only public entry-point
            // that drives NetPump.Tick() is ScriptBridge.InvokeSwapEvents,
            // which ALSO calls into the engine UI FFI (acacia_ui_events_read)
            // -- so calling it from a sample requires a fully booted Rust
            // runtime. REPORT.md API gap #5: NetPump.Tick is `internal`
            // and there is no public pump primitive for game code that
            // wants to drive the loop directly. We swallow the FFI error
            // when running headless.
            if (wireUp)
            {
                try { ScriptBridge.InvokeSwapEvents(); }
                catch (EntryPointNotFoundException) { /* headless, no engine */ }
                catch (DllNotFoundException) { /* headless, no engine */ }
            }

            // 2. Side-by-side simulation.
            if (cfg.Role == GameSession.Role.Server || cfg.Role == GameSession.Role.Host)
            {
                combat.TickServer(dt);
                PickupSpawned? spawned = spawner?.TickServer(dt);
                if (spawned is { } p)
                {
                    BroadcastSafe(in p);
                }

                if (tick % 60 == 30)  // every two seconds
                {
                    chat.Broadcast("server", $"tick {tick}, peers={session.Peers.Count}");
                }

                // Server simulates an NPC firing every ~3s to exercise the RPC fan-out.
                if (tick % 90 == 0)
                {
                    serverFireSeq++;
                    var dir = new Vector3(MathF.Sin(tick * 0.1f), 0, MathF.Cos(tick * 0.1f));
                    Log.Info($"[Program][server] simulating server-side fire #{serverFireSeq}; " +
                             $"invoking generated [ClientRpc] dispatchers " +
                             $"PlayMuzzleFlashUnpacked / AnnounceHitUnpacked / NotifyAmmoCount");

                    uint s1 = Acacia.Engine.Generated.NetworkRegistration
                        .Rpc_Acacia_Samples_MultiplayerDemo_Combat_PlayMuzzleFlashUnpacked(
                            playerState.Position.X, playerState.Position.Y, playerState.Position.Z);
                    uint s2 = Acacia.Engine.Generated.NetworkRegistration
                        .Rpc_Acacia_Samples_MultiplayerDemo_Combat_AnnounceHitUnpacked(
                            playerState.Name, dir.X, dir.Y, dir.Z);
                    uint s3 = Acacia.Engine.Generated.NetworkRegistration
                        .Rpc_Acacia_Samples_MultiplayerDemo_Combat_NotifyAmmoCount(
                            playerState.Ammo);

                    Log.Info($"[Program][server] dispatcher statuses: " +
                             $"PlayMuzzleFlashUnpacked={s1} AnnounceHitUnpacked={s2} NotifyAmmoCount={s3}");

                    // Also run them locally so the demo's stdout shows the
                    // method body firing in managed-only mode.
                    combat.PlayMuzzleFlashUnpacked(playerState.Position.X,
                                                   playerState.Position.Y,
                                                   playerState.Position.Z);
                    combat.AnnounceHitUnpacked(playerState.Name, dir.X, dir.Y, dir.Z);
                    combat.NotifyAmmoCount(playerState.Ammo);
                }
            }

            if (cfg.Role == GameSession.Role.Client || cfg.Role == GameSession.Role.Host)
            {
                // Drive a scripted "WASD" pattern so the prediction lane
                // produces deterministic, observable output without a real keyboard.
                Vector2 wasd = WasdForTick(tick);
                MoveIntent? intent = controller.PredictLocalMovement(wasd, dt);
                if (intent is { } mi)
                {
                    SendSafe(in mi, SendTarget.Server);
                }

                if (tick % 90 == 15)  // ~every 3s
                {
                    clientFireSeq++;
                    var dir = new Vector3(0, 0, 1);
                    Log.Info($"[Program][client] firing locally #{clientFireSeq}; " +
                             $"invoking the generated [ServerRpc] dispatcher " +
                             $"Rpc_*_Combat_RequestFireUnpacked");

                    // Call the source-generator-emitted dispatcher. This is
                    // the "real" ServerRpc invocation: the dispatcher
                    // bincode-encodes (dx, dy, dz) and forwards through
                    // acacia_net_rpc_send. On the wire-up path this lands
                    // on the server which runs RequestFireUnpacked ->
                    // RequestFire. In MANAGED-ONLY mode the FFI returns
                    // status=111 (WorldUnavailable) which we swallow.
                    uint status = Acacia.Engine.Generated.NetworkRegistration
                        .Rpc_Acacia_Samples_MultiplayerDemo_Combat_RequestFireUnpacked(
                            dir.X, dir.Y, dir.Z);
                    if (status != 0)
                    {
                        Log.Warn($"[Program][client] generated RequestFireUnpacked dispatcher " +
                                 $"returned status={status} (expected 0 on a live session; " +
                                 $"111=WorldUnavailable in managed-only mode)");
                    }

                    // Also run the method directly so the rest of the demo
                    // (HUD update, AnnounceHit) emits visibly even in
                    // managed-only mode.
                    combat.RequestFire(dir);
                }

                if (tick % 60 == 0)
                {
                    chat.SendToServer(Log.Role, $"hello from {Log.Role} at tick {tick}");
                }

                // Synthesise a server-snapshot reconciliation every ~4s.
                // In a live session this would land via Network.OnMessage<PositionSnapshot>.
                if (tick % 120 == 60)
                {
                    uint ackedSeq = (uint)Math.Max(0, controller_NextSeqApprox(tick) - 4);
                    Vector3 authoritativePos = playerState.Position
                        + new Vector3(0.02f, 0, 0.02f);  // tiny intentional divergence
                    Log.Info($"[Program][client] synthesising server snapshot " +
                             $"ackedSeq={ackedSeq} authPos=({authoritativePos.X:F3},{authoritativePos.Y:F3},{authoritativePos.Z:F3})");
                    controller.Reconcile(ackedSeq, authoritativePos);
                }
            }

            // 3. Once per second, print replicated state snapshot.
            if (tick % TickHz == 0)
            {
                Log.Info($"[STATE] t={tick / TickHz,2}s {playerState.OneLineSummary()} " +
                         $"server={Network.IsServer} client={Network.IsClient} " +
                         $"peers={session.Peers.Count}");
            }

            Thread.Sleep(TickMs);
        }

        Log.Info($"[Program] session reached {SessionSeconds}s deadline; tearing down");
        chat.Stop();
        session.Stop();

        // Final summary.
        Log.Info($"[Program] FINAL pos={playerState.Position} health={playerState.Health} ammo={playerState.Ammo}");
        Log.Info($"[Program] chat messages received: {chat.Received.Count}");
        if (spawner != null)
            Log.Info($"[Program] pickups spawned: {spawner.Spawned.Count}");

        return 0;
    }

    // Rough monotonically-increasing seq tracker for synthesising snapshots.
    private static int controller_NextSeqApprox(int tick) => tick;

    private static Vector2 WasdForTick(int tick)
    {
        // Deterministic loop: forward 30 ticks, right 30 ticks, back, left.
        int phase = (tick / 30) % 4;
        return phase switch
        {
            0 => new Vector2(0, 1),
            1 => new Vector2(1, 0),
            2 => new Vector2(0, -1),
            _ => new Vector2(-1, 0),
        };
    }

    // Per-type one-shot warning -- the registry gap means every Send fails
    // identically; printing once keeps the demo log readable.
    private static readonly System.Collections.Concurrent.ConcurrentDictionary<string, bool> _warnedSend = new();

    private static void BroadcastSafe<T>(in T msg) where T : struct, INetMessage
    {
        try { Network.Broadcast(in msg, ChannelKind.ReliableOrdered); }
        catch (Exception ex)
        {
            if (_warnedSend.TryAdd($"B/{typeof(T).Name}", true))
                Log.Warn($"[Program] Broadcast<{typeof(T).Name}> failed (logged once): {ex.Message}");
        }
    }

    private static void SendSafe<T>(in T msg, SendTarget target) where T : struct, INetMessage
    {
        try { Network.Send(in msg, target, ChannelKind.ReliableOrdered); }
        catch (Exception ex)
        {
            if (_warnedSend.TryAdd($"S/{typeof(T).Name}/{target}", true))
                Log.Warn($"[Program] Send<{typeof(T).Name}>({target}) failed (logged once): {ex.Message}");
        }
    }

    private static void DumpGeneratedSurface()
    {
        // Reflect into the generated NetworkRegistration class to prove the
        // source generator ran and registered every attribute the demo
        // declared. This is the strongest end-to-end signal that the
        // pipeline through `dotnet/Acacia/SourceGenerator/NetworkingGenerator.cs`
        // produced what the spec promised.
        var t = Type.GetType("Acacia.Engine.Generated.NetworkRegistration, MultiplayerDemo");
        if (t == null)
        {
            Log.Warn("[Program] NetworkRegistration NOT found -- the source generator did not run.");
            return;
        }
        Log.Info("[Program] ==== Source-generator output ====");
        DumpField(t, "Messages");
        DumpField(t, "Rpcs");
        DumpField(t, "ReplicatedFields");
        DumpField(t, "SideRestrictions");
        DumpField(t, "SideMethods");
        Log.Info("[Program] ==================================");
    }

    private static void DumpField(Type t, string name)
    {
        var f = t.GetField(name);
        if (f == null) { Log.Warn($"  {name}: <missing>"); return; }
        if (f.GetValue(null) is Array arr)
        {
            Log.Info($"  {name}.Length = {arr.Length}");
            int i = 0;
            foreach (object? entry in arr)
            {
                if (i++ > 8) { Log.Info("    ..."); break; }
                Log.Info("    " + DescribeEntry(entry));
            }
        }
    }

    private static string DescribeEntry(object? entry)
    {
        if (entry == null) return "<null>";
        var sb = new System.Text.StringBuilder();
        sb.Append(entry.GetType().Name).Append('(');
        var fields = entry.GetType().GetFields();
        bool first = true;
        foreach (var fld in fields)
        {
            if (!first) sb.Append(", ");
            first = false;
            object? v = fld.GetValue(entry);
            if (v is ulong ul) sb.Append(fld.Name).Append("=0x").Append(ul.ToString("X16"));
            else sb.Append(fld.Name).Append('=').Append(v);
        }
        sb.Append(')');
        return sb.ToString();
    }

    private static void Banner(DemoConfig cfg)
    {
        Log.Info("===========================================================");
        Log.Info("  Acacia W8 multiplayer-demo                                ");
        Log.Info($"  role={cfg.Role}  port={cfg.Port}  connect={cfg.ConnectAddress}");
        Log.Info($"  session=30s tick={TickHz}Hz                              ");
        Log.Info("===========================================================");
    }

    private static int PrintUsage()
    {
        Console.Error.WriteLine("usage: dotnet run -- {--server | --client <host:port> | --host} [--port N]");
        return 2;
    }

    private sealed class DemoConfig
    {
        public required GameSession.Role Role;
        public ushort Port = 7777;
        public string? ConnectAddress;
    }

    private static DemoConfig? ParseArgs(string[] args)
    {
        if (args.Length == 0) return null;
        GameSession.Role? role = null;
        ushort port = 7777;
        string? connect = null;
        for (int i = 0; i < args.Length; i++)
        {
            switch (args[i])
            {
                case "--server": role = GameSession.Role.Server; break;
                case "--host":   role = GameSession.Role.Host; break;
                case "--client":
                    role = GameSession.Role.Client;
                    if (i + 1 < args.Length && !args[i + 1].StartsWith("--"))
                    {
                        connect = args[++i];
                        // Parse host:port if present.
                        int colon = connect.LastIndexOf(':');
                        if (colon > 0 && ushort.TryParse(connect.AsSpan(colon + 1), out ushort p))
                            port = p;
                    }
                    break;
                case "--port":
                    if (i + 1 < args.Length && ushort.TryParse(args[++i], out ushort pp))
                        port = pp;
                    break;
            }
        }
        if (role == null) return null;
        return new DemoConfig { Role = role.Value, Port = port, ConnectAddress = connect };
    }
}

