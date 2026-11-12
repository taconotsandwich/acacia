using System.ComponentModel;
using System.Runtime.CompilerServices;

namespace Acacia.Engine;

/// <summary>
/// Reference implementations declared by another assembly. The declaring assembly does not
/// weave them, so the consumer generates a storage class with the same public fields, which it
/// weaves instead. A foreign object is stored through that storage: the first store copies its
/// public fields into a new storage object, and every read of the stored reference returns the
/// one foreign object that belongs to the storage, created from the stored fields after a load.
/// </summary>
public static partial class ScriptReferenceRuntime
{
    private sealed class ForeignReferenceAdapter
    {
        internal ForeignReferenceAdapter(
            Func<object> createForeign,
            Func<object> createStorage,
            Action<object, object> copyToStorage,
            Action<object, object> copyToForeign)
        {
            CreateForeign = createForeign;
            CreateStorage = createStorage;
            CopyToStorage = copyToStorage;
            CopyToForeign = copyToForeign;
        }

        internal Func<object> CreateForeign { get; }
        internal Func<object> CreateStorage { get; }
        internal Action<object, object> CopyToStorage { get; }
        internal Action<object, object> CopyToForeign { get; }
    }

    private static readonly object ForeignGate = new();
    private static readonly Dictionary<Type, ForeignReferenceAdapter> AdaptersByForeignType = new();
    private static readonly Dictionary<Type, ForeignReferenceAdapter> AdaptersByStorageType = new();
    private static readonly ConditionalWeakTable<object, IAcaciaReferenceObject> StorageByForeign = new();
    private static readonly ConditionalWeakTable<IAcaciaReferenceObject, object> ForeignByStorage = new();

    /// <summary>
    /// Registers <typeparamref name="TStorage"/>, a class this assembly generated and wove, as
    /// the storage of <typeparamref name="TForeign"/>, a reference implementation declared by
    /// another assembly. Every consumer registers its own storage; the first registration for a
    /// foreign type stores it, and every registered storage reads back as the foreign type.
    /// </summary>
    [EditorBrowsable(EditorBrowsableState.Never)]
    public static void RegisterForeignReference<TForeign, TStorage>(
        Func<TForeign> createForeign,
        Func<TStorage> createStorage,
        Action<TForeign, TStorage> copyToStorage,
        Action<TStorage, TForeign> copyToForeign)
        where TForeign : class
        where TStorage : class
    {
        ArgumentNullException.ThrowIfNull(createForeign);
        ArgumentNullException.ThrowIfNull(createStorage);
        ArgumentNullException.ThrowIfNull(copyToStorage);
        ArgumentNullException.ThrowIfNull(copyToForeign);
        if (!typeof(IAcaciaReferenceObject).IsAssignableFrom(typeof(TStorage)))
        {
            throw new InvalidOperationException(
                $"Foreign reference storage {DescribeImplementation(typeof(TStorage))} was not " +
                "processed by the Acacia reference weaver.");
        }

        var adapter = new ForeignReferenceAdapter(
            () => createForeign(),
            () => createStorage(),
            (foreign, storage) => copyToStorage((TForeign)foreign, (TStorage)storage),
            (storage, foreign) => copyToForeign((TStorage)storage, (TForeign)foreign));
        lock (ForeignGate)
        {
            AdaptersByForeignType.TryAdd(typeof(TForeign), adapter);
            AdaptersByStorageType.TryAdd(typeof(TStorage), adapter);
        }
    }

    /// <summary>
    /// The value a serialized reference field stores for <paramref name="value"/>: the storage
    /// of a registered foreign object, created with its public fields on its first store, or
    /// <paramref name="value"/> itself.
    /// </summary>
    internal static object? StoredReferenceValue(object? value)
    {
        if (value is null or IAcaciaReferenceObject)
            return value;
        ForeignReferenceAdapter? adapter;
        lock (ForeignGate)
        {
            if (StorageByForeign.TryGetValue(value, out IAcaciaReferenceObject? existing))
                return existing;
            if (!AdaptersByForeignType.TryGetValue(value.GetType(), out adapter))
                return value;
        }

        var storage = (IAcaciaReferenceObject)adapter.CreateStorage();
        adapter.CopyToStorage(value, storage);
        lock (ForeignGate)
        {
            if (StorageByForeign.TryGetValue(value, out IAcaciaReferenceObject? raced))
                return raced;
            StorageByForeign.Add(value, storage);
            ForeignByStorage.Add(storage, value);
        }
        return storage;
    }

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
            if (ForeignByStorage.TryGetValue(storage, out object? existing))
                return existing;
            if (!AdaptersByStorageType.TryGetValue(storage.GetType(), out adapter))
                return resolved;
        }

        object foreign = adapter.CreateForeign();
        adapter.CopyToForeign(storage, foreign);
        lock (ForeignGate)
        {
            if (ForeignByStorage.TryGetValue(storage, out object? raced))
                return raced;
            ForeignByStorage.Add(storage, foreign);
            StorageByForeign.AddOrUpdate(foreign, storage);
        }
        return foreign;
    }
}
