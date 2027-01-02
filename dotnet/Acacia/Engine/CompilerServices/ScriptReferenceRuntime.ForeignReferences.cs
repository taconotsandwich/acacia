using System.ComponentModel;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;

namespace Acacia.Engine.CompilerServices;

/// <summary>
/// Reference implementations declared by another assembly. The declaring assembly does not
/// weave them, so the consumer generates a storage class with the same public fields, which it
/// weaves instead. A foreign object and its storage are linked for as long as either lives: a
/// store of the foreign object, and the end of each script callback for an attached storage,
/// copies into the storage every public field the script changed since the last copy, and into
/// the foreign object every other field storage changed since then, such as by an inspector
/// edit, replication or an undo. Every read of the storage returns the one foreign object
/// linked to it, created from the stored fields after a load.
/// </summary>
public static partial class ScriptReferenceRuntime
{
    private sealed class ForeignReferenceAdapter
    {
        internal ForeignReferenceAdapter(
            Func<object> createForeign,
            Func<IAcaciaReferenceObject> createStorage,
            Action<object, IAcaciaReferenceObject, IAcaciaReferenceObject> sync,
            Action<IAcaciaReferenceObject, object, IAcaciaReferenceObject> load
        )
        {
            CreateForeign = createForeign;
            CreateStorage = createStorage;
            Sync = sync;
            Load = load;
        }

        internal Func<object> CreateForeign { get; }
        internal Func<IAcaciaReferenceObject> CreateStorage { get; }
        internal Action<object, IAcaciaReferenceObject, IAcaciaReferenceObject> Sync { get; }
        internal Action<IAcaciaReferenceObject, object, IAcaciaReferenceObject> Load { get; }
    }

    /// <summary>
    /// A foreign object and its storage, with a second, never-attached storage that holds the
    /// field values last copied between the two. A sync compares both sides with that copy, so
    /// it writes the storage only where the script changed a field, and the foreign object only
    /// where storage changed a field the script did not; the script wins a field both changed.
    /// </summary>
    private sealed class ForeignLink
    {
        private readonly ForeignReferenceAdapter _adapter;
        private readonly IAcaciaReferenceObject _synced;

        internal ForeignLink(ForeignReferenceAdapter adapter, object foreign, IAcaciaReferenceObject storage)
        {
            _adapter = adapter;
            _synced = adapter.CreateStorage();
            Foreign = foreign;
            Storage = storage;
        }

        internal object Foreign { get; }
        internal IAcaciaReferenceObject Storage { get; }

        internal void Sync() => _adapter.Sync(Foreign, Storage, _synced);

        internal void Load() => _adapter.Load(Storage, Foreign, _synced);
    }

    private static readonly object ForeignGate = new();
    private static readonly Dictionary<Type, ForeignReferenceAdapter> AdaptersByForeignType = new();
    private static readonly Dictionary<Type, ForeignReferenceAdapter> AdaptersByStorageType = new();
    private static readonly ConditionalWeakTable<object, ForeignLink> LinksByForeign = new();
    private static readonly ConditionalWeakTable<IAcaciaReferenceObject, ForeignLink> LinksByStorage = new();
    private static readonly List<WeakReference<ForeignLink>> ForeignLinksForSync = new();
    private static bool _hasForeignLinks;
    private static int _foreignLinkGeneration;

    /// <summary>
    /// Registers <typeparamref name="TStorage"/>, a class this assembly generated and wove, as
    /// the storage of <typeparamref name="TForeign"/>, a reference implementation declared by
    /// another assembly. Every consumer registers its own storage; the first registration for a
    /// foreign type stores it, and every registered storage reads back as the foreign type.
    /// <paramref name="sync"/> copies each field in which the foreign object differs from the
    /// last copy into the storage and the last copy, and each other field in which the storage
    /// differs from the last copy into the foreign object and the last copy;
    /// <paramref name="load"/> copies every stored field into the foreign object and the last
    /// copy.
    /// </summary>
    [EditorBrowsable(EditorBrowsableState.Never)]
    public static void RegisterForeignReference<TForeign, TStorage>(
        Func<TForeign> createForeign,
        Func<TStorage> createStorage,
        Action<TForeign, TStorage, TStorage> sync,
        Action<TStorage, TForeign, TStorage> load
    )
        where TForeign : class
        where TStorage : class
    {
        ArgumentNullException.ThrowIfNull(createForeign);
        ArgumentNullException.ThrowIfNull(createStorage);
        ArgumentNullException.ThrowIfNull(sync);
        ArgumentNullException.ThrowIfNull(load);
        if (!typeof(IAcaciaReferenceObject).IsAssignableFrom(typeof(TStorage)))
        {
            throw new InvalidOperationException(
                $"Foreign reference storage {DescribeImplementation(typeof(TStorage))} was not "
                    + "processed by the Acacia reference weaver."
            );
        }

        var adapter = new ForeignReferenceAdapter(
            () => createForeign(),
            () => (IAcaciaReferenceObject)createStorage(),
            (foreign, storage, synced) => sync((TForeign)foreign, (TStorage)storage, (TStorage)synced),
            (storage, foreign, synced) => load((TStorage)storage, (TForeign)foreign, (TStorage)synced)
        );
        lock (ForeignGate)
        {
            AdaptersByForeignType.TryAdd(typeof(TForeign), adapter);
            AdaptersByStorageType.TryAdd(typeof(TStorage), adapter);
        }
    }

    /// <summary>
    /// True when an unmanaged field's value, on the foreign object or in storage, is not, bit
    /// for bit, the one last copied, so a change such as 0 to -0 is copied.
    /// </summary>
    [EditorBrowsable(EditorBrowsableState.Never)]
    public static bool ForeignBitsChanged<T>(T current, T synced)
        where T : unmanaged =>
        !MemoryMarshal
            .AsBytes(new ReadOnlySpan<T>(in current))
            .SequenceEqual(MemoryMarshal.AsBytes(new ReadOnlySpan<T>(in synced)));

    /// <summary>
    /// True when any other field's value, on the foreign object or in storage, is not equal to
    /// the one last copied.
    /// </summary>
    [EditorBrowsable(EditorBrowsableState.Never)]
    public static bool ForeignValueChanged<T>(T current, T synced) =>
        !EqualityComparer<T>.Default.Equals(current, synced);

    /// <summary>
    /// The value a serialized reference field stores for <paramref name="value"/>: the storage
    /// of a registered foreign object, synced with it, or <paramref name="value"/> itself.
    /// </summary>
    internal static object? StoredReferenceValue(object? value)
    {
        ForeignLink? link = LinkOfForeign(value);
        if (link is null)
            return value;
        if (!link.Storage.AcaciaReferenceAttachment.IsCollected)
            link.Sync();
        return link.Storage;
    }

    /// <summary>
    /// The object that stands for <paramref name="value"/> where only its identity and
    /// attachment matter, such as hashing and ordering: the storage of a registered foreign
    /// object, linked without copying a field, or <paramref name="value"/> itself.
    /// </summary>
    internal static object? StoredReferenceIdentity(object? value) => LinkOfForeign(value)?.Storage ?? value;

    /// <summary>
    /// The value a serialized reference field reads for <paramref name="resolved"/>: the
    /// foreign object of a registered storage, created from the stored fields the first time
    /// the storage is read, or <paramref name="resolved"/> itself.
    /// </summary>
    internal static object? ReadReferenceValue(object? resolved)
    {
        if (resolved is not IAcaciaReferenceObject storage)
            return resolved;
        ForeignReferenceAdapter? adapter;
        lock (ForeignGate)
        {
            if (LinksByStorage.TryGetValue(storage, out ForeignLink? existing))
                return existing.Foreign;
            if (!AdaptersByStorageType.TryGetValue(storage.GetType(), out adapter))
                return resolved;
        }

        var link = new ForeignLink(adapter, adapter.CreateForeign(), storage);
        link.Load();
        lock (ForeignGate)
        {
            if (LinksByStorage.TryGetValue(storage, out ForeignLink? raced))
                return raced.Foreign;
            AddLink(link);
        }
        return link.Foreign;
    }

    /// <summary>
    /// Syncs every attached storage with its foreign object: the fields the script changed go
    /// to storage, and the fields only storage changed come back to the foreign object, which
    /// the script sees from its next callback. Runs where a script callback's woven field
    /// writes commit, so the script's changes reach native storage, and every save, with them.
    /// A detached storage is synced when it is stored.
    /// </summary>
    internal static void SyncAttachedForeignReferences()
    {
        if (!Volatile.Read(ref _hasForeignLinks))
            return;
        int generation = Volatile.Read(ref _foreignLinkGeneration);
        var nextLink = 0;
        while (TakeForeignLinkForSync(generation, ref nextLink) is { } link)
        {
            if (link.Storage.AcaciaReferenceAttachment.IsAttached)
                link.Sync();
        }
    }

    /// <summary>
    /// Forgets every registered storage and every link, so the storage types a reloaded consumer
    /// registers take effect and no table keeps an unloaded context's types alive. A foreign
    /// object that outlives the reload is linked to a new storage when it is next stored, and a
    /// callback end copies into no storage linked before the reset.
    /// </summary>
    private static void ResetForeignReferences()
    {
        lock (ForeignGate)
        {
            AdaptersByForeignType.Clear();
            AdaptersByStorageType.Clear();
            LinksByForeign.Clear();
            LinksByStorage.Clear();
            ForeignLinksForSync.Clear();
            Interlocked.Increment(ref _foreignLinkGeneration);
            Volatile.Write(ref _hasForeignLinks, false);
        }
    }

    private static ForeignLink? TakeForeignLinkForSync(int generation, ref int nextLink)
    {
        lock (ForeignGate)
        {
            if (generation != _foreignLinkGeneration)
                return null;
            while (nextLink < ForeignLinksForSync.Count)
            {
                WeakReference<ForeignLink> weakLink = ForeignLinksForSync[nextLink];
                if (weakLink.TryGetTarget(out ForeignLink? link))
                {
                    nextLink++;
                    return link;
                }
                ForeignLinksForSync.RemoveAt(nextLink);
            }
        }
        return null;
    }

    private static ForeignLink? LinkOfForeign(object? value)
    {
        if (value is null or IAcaciaReferenceObject)
            return null;
        ForeignReferenceAdapter? adapter;
        lock (ForeignGate)
        {
            if (LinksByForeign.TryGetValue(value, out ForeignLink? existing))
                return existing;
            if (!AdaptersByForeignType.TryGetValue(value.GetType(), out adapter))
                return null;
        }

        var link = new ForeignLink(adapter, value, adapter.CreateStorage());
        lock (ForeignGate)
        {
            if (LinksByForeign.TryGetValue(value, out ForeignLink? raced))
                return raced;
            AddLink(link);
        }
        return link;
    }

    private static void AddLink(ForeignLink link)
    {
        LinksByForeign.AddOrUpdate(link.Foreign, link);
        LinksByStorage.AddOrUpdate(link.Storage, link);
        ForeignLinksForSync.Add(new WeakReference<ForeignLink>(link));
        Volatile.Write(ref _hasForeignLinks, true);
    }
}
