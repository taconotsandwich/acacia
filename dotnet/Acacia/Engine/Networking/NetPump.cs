// `NetSession` is the managed view of the world-owned network session and the
// implementation backing `Network.*` through `SessionManager.Default`.
//
// Threading: every entry-point assumes it is being called from the engine
// thread inside a `with_world` window (the FFI side handles the
// world-pointer guard). The per-tick pumps drain raw inboxes and the event
// stream from the same thread.

using System.Buffers;
using Acacia.Engine.CompilerServices;

namespace Acacia.Engine.Networking;

internal static class NetPump
{
    private static readonly HashSet<NetSession> Sessions = new();
    private static readonly object Lock = new();

    public static void Register(NetSession session)
    {
        lock (Lock)
            Sessions.Add(session);
    }

    public static void Unregister(NetSession session)
    {
        lock (Lock)
            Sessions.Remove(session);
    }

    /// <summary>
    /// Drive one engine tick of the network pumps. Called by the engine
    /// thread from <c>ScriptBridge.InvokeSwapEvents</c>. Safe to call when
    /// no session has been created (no work is done).
    /// </summary>
    internal static void DispatchEngineEvent(in FfiEngineEvent evt, ReadOnlySpan<byte> payload)
    {
        NetSession[] snapshot;
        lock (Lock)
        {
            if (Sessions.Count == 0)
                return;
            snapshot = Sessions.ToArray();
        }

        NetLifecycleEvent lifecycleEvent = NetSession.DecodeEngineEvent(in evt, payload);
        foreach (var session in snapshot)
        {
            if (!session.CanReceiveNativeEngineEvent)
                continue;
            try
            {
                session.ApplyLifecycleEvent(in lifecycleEvent);
            }
            catch (Exception ex) when (!ScriptBridge.IsDispatchFatal(ex))
            {
                Console.Error.WriteLine($"[Acacia.Net] Engine event dispatch failed: {ex}");
            }
        }
    }

    internal static void Tick()
    {
        NetSession[] snapshot;
        lock (Lock)
        {
            if (Sessions.Count == 0)
                return;
            snapshot = Sessions.ToArray();
        }

        foreach (var session in snapshot)
        {
            if (!session.CanPumpOnCurrentThread)
                continue;
            try
            {
                session.DrainEvents();
                session.DrainInboxes();
            }
            catch (Exception ex) when (!ScriptBridge.IsDispatchFatal(ex))
            {
                Console.Error.WriteLine($"[Acacia.Net] Pump tick failed: {ex}");
            }
        }
    }

    internal static NetSession[] TakeAllForPlayExit()
    {
        lock (Lock)
        {
            NetSession[] live = Sessions.ToArray();
            Sessions.Clear();
            return live;
        }
    }

    internal static NetSession[] SnapshotForPlayExit()
    {
        lock (Lock)
            return Sessions.ToArray();
    }

    internal static bool IsEmpty
    {
        get
        {
            lock (Lock)
                return Sessions.Count == 0;
        }
    }
}
