// Public managed networking API. Sugar layer over `SessionManager.Default`
// (see NetSession.cs); each call routes through the world-owned session.
//
// Authoritative spec for the C ABI this binds against:
//   crates/acacia-net-ffi/src/lib.rs
//
// NativeAOT compliance: no reflection, no MakeGenericType, no DynamicMethod.
// Generic methods like `Send<T>` are allowed because the C# source generator
// emits concrete instantiations at user call sites.

using System.Diagnostics.CodeAnalysis;

namespace Acacia.Engine.Networking;

internal static class SessionManager
{
    private static NetSession? _default;
    private static readonly object Lock = new();
    private static readonly List<NetSession> FailedAdministrativeSessions = new();

    public static NetSession Default
    {
        get
        {
            if (_default != null)
                return _default;
            lock (Lock)
            {
                _default ??= NetSession.CreateDefault();
            }
            return _default;
        }
    }

    internal static bool TryGetExistingDefault([NotNullWhen(true)] out NetSession? session)
    {
        lock (Lock)
        {
            session = _default;
            return session is not null;
        }
    }

    /// <summary>For tests / teardown: replace the default session.</summary>
    internal static void ResetDefault(NetSession? replacement = null)
    {
        lock (Lock)
        {
            var existing = _default;
            existing?.Dispose();
            _default = replacement;
        }
    }

    internal static bool ResetForPlayExit()
    {
        NetSession[] retained;
        lock (Lock)
        {
            _default = null;
            retained = FailedAdministrativeSessions.ToArray();
            FailedAdministrativeSessions.Clear();
        }

        bool succeeded = true;
        foreach (NetSession session in retained.Concat(NetPump.TakeAllForPlayExit()).Distinct())
        {
            if (!session.AbandonForPlayExit())
            {
                succeeded = false;
                lock (Lock)
                    FailedAdministrativeSessions.Add(session);
            }
        }
        return succeeded;
    }

    internal static bool QuiesceManagedBackendsForPlayExit()
    {
        NetSession[] sessions;
        lock (Lock)
        {
            IEnumerable<NetSession> tracked = FailedAdministrativeSessions.Concat(NetPump.SnapshotForPlayExit());
            if (_default is not null)
                tracked = tracked.Append(_default);
            sessions = tracked.Distinct().ToArray();
        }
        bool succeeded = true;
        foreach (NetSession session in sessions)
        {
            try
            {
                succeeded &= session.QuiesceManagedBackendForPlayExit();
            }
            catch
            {
                succeeded = false;
            }
        }
        return succeeded;
    }

    internal static void ResumeManagedPlayGeneration()
    {
        NetSession[] sessions;
        lock (Lock)
        {
            IEnumerable<NetSession> tracked = FailedAdministrativeSessions.Concat(NetPump.SnapshotForPlayExit());
            if (_default is not null)
                tracked = tracked.Append(_default);
            sessions = tracked.Distinct().ToArray();
        }
        foreach (NetSession session in sessions)
            session.ResumeManagedPlayGeneration();
    }

    internal static bool CanBeginPlayGeneration
    {
        get
        {
            lock (Lock)
            {
                return _default is null && FailedAdministrativeSessions.Count == 0 && NetPump.IsEmpty;
            }
        }
    }
}
