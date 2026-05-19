using System.ComponentModel;

namespace Acacia.Engine;

/// <summary>
/// Registry for ECS-backed serialized field synchronization delegates.
/// Populated by source-generated ScriptSync.RegisterAll() at startup.
/// </summary>
[EditorBrowsable(EditorBrowsableState.Never)]
public static class SyncRegistry
{
    internal readonly struct SyncEntry
    {
        public readonly int BlobSize;
        public readonly Action<object, nint> ToEcs;
        public readonly Action<nint, object> FromEcs;

        public SyncEntry(int blobSize, Action<object, nint> toEcs, Action<nint, object> fromEcs)
        {
            BlobSize = blobSize;
            ToEcs = toEcs;
            FromEcs = fromEcs;
        }
    }

    private static readonly Dictionary<ulong, SyncEntry> Entries = new();

    /// <summary>
    /// Register sync delegates for a script type. Called by generated ScriptSync.RegisterAll().
    /// </summary>
    public static void Register(ulong typeId, int blobSize,
        Action<object, nint> toEcs, Action<nint, object> fromEcs)
    {
        Entries[typeId] = new SyncEntry(blobSize, toEcs, fromEcs);
    }

    internal static bool TryGet(ulong typeId, out SyncEntry entry)
        => Entries.TryGetValue(typeId, out entry);

    internal static bool HasEntry(ulong typeId)
        => Entries.ContainsKey(typeId);

    internal static void Clear()
        => Entries.Clear();
}
