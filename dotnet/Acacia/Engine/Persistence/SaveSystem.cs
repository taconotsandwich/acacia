using System.Collections.Concurrent;

namespace Acacia.Engine.Persistence;

public enum SaveStorageAvailability
{
    Available,
    Unavailable,
}

public readonly record struct SaveStorageStatus(
    SaveStorageAvailability Availability,
    string Detail)
{
    public bool IsAvailable => Availability == SaveStorageAvailability.Available;

    public static SaveStorageStatus Available() =>
        new(SaveStorageAvailability.Available, string.Empty);

    public static SaveStorageStatus Unavailable(string detail) =>
        new(SaveStorageAvailability.Unavailable, detail);
}

public static partial class SaveSystem
{
    private static readonly ConcurrentDictionary<int, SemaphoreSlim> SlotLocks = new();
    private static readonly ConcurrentDictionary<ulong, NativeSaveOperation> PendingNativeOperations = new();
    private static readonly object AutoSaveGate = new();
    private static IAutoSaveRunner? s_autoSaveRunner;
    private static float s_autoSaveElapsed;

    public static void Register<T>()
        where T : class, new()
    {
        SaveSlot<T>.Descriptor = new SaveDescriptor<T>(PersistenceRegistry.GetSave<T>());
    }

    public static void Write<T>(
        int slotIndex,
        T data,
        SaveMetadata? metadata = null)
        where T : class, new()
    {
        ArgumentNullException.ThrowIfNull(data);
        ValidateSlotIndex(slotIndex);

        var gate = SlotLock(slotIndex);
        gate.Wait();
        try
        {
            var descriptor = DescriptorFor<T>();
            byte[] encoded = descriptor.Codec.Encode(data);
            WriteEncoded(slotIndex, encoded, metadata);
        }
        finally
        {
            gate.Release();
        }
    }

    public static SaveReadResult<T> Read<T>(int slotIndex)
        where T : class, new()
    {
        ValidateSlotIndex(slotIndex);

        var gate = SlotLock(slotIndex);
        gate.Wait();
        try
        {
            var descriptor = DescriptorFor<T>();
            NativeSaveResult read = ReadNative(slotIndex);
            if (!read.Exists)
                return SaveReadResult<T>.Missing;

            RequireSaveSchemaV1(read.SchemaVersion);
            var data = descriptor.Codec.Decode(read.Bytes);
            return new SaveReadResult<T>(true, data, SaveSchemaV1);
        }
        finally
        {
            gate.Release();
        }
    }

    public static T ReadOrDefault<T>(int slotIndex)
        where T : class, new()
    {
        var result = Read<T>(slotIndex);
        return result.Exists ? result.Data! : new T();
    }

    public static IReadOnlyList<SaveSlotInfo> ListSlots()
    {
        byte[] bytes = ListSlotsNative();
        if (bytes.Length == 0)
            return Array.Empty<SaveSlotInfo>();

        var nativeSlots = DecodeNativeSlotInfos(bytes);
        var slots = new SaveSlotInfo[nativeSlots.Length];
        for (int i = 0; i < nativeSlots.Length; i++)
            slots[i] = nativeSlots[i].ToPublic();

        return slots;
    }

    public static bool Exists(int slotIndex)
    {
        ValidateSlotIndex(slotIndex);

        var gate = SlotLock(slotIndex);
        gate.Wait();
        try
        {
            unsafe
            {
                byte exists = 0;
                StatusCode status = global::Acacia.Engine.NativeMethods.acacia_save_exists(
                    (uint)slotIndex,
                    (nint)(&exists));
                ThrowIfFailed(status, "Failed to check save slot existence");
                return ReadNativeBoolByte(exists, "save slot existence");
            }
        }
        finally
        {
            gate.Release();
        }
    }

    public static SaveStorageStatus GetStorageStatus()
    {
        try
        {
            _ = ListSlots();
            return SaveStorageStatus.Available();
        }
        catch (Exception ex) when (IsStorageStatusException(ex))
        {
            return SaveStorageStatus.Unavailable(ex.Message);
        }
    }

    public static void DeleteSlot(int slotIndex)
    {
        ValidateSlotIndex(slotIndex);

        var gate = SlotLock(slotIndex);
        gate.Wait();
        try
        {
            StatusCode status = global::Acacia.Engine.NativeMethods.acacia_save_delete((uint)slotIndex);
            ThrowIfFailed(status, "Failed to delete save slot");
        }
        finally
        {
            gate.Release();
        }
    }

    public static async ValueTask WriteAsync<T>(
        int slotIndex,
        T data,
        SaveMetadata? metadata = null,
        CancellationToken cancellationToken = default)
        where T : class, new()
    {
        ArgumentNullException.ThrowIfNull(data);
        ValidateSlotIndex(slotIndex);

        var gate = SlotLock(slotIndex);
        await gate.WaitAsync(cancellationToken).ConfigureAwait(false);
        try
        {
            cancellationToken.ThrowIfCancellationRequested();
            await WriteObjectCoreAsync(
                slotIndex,
                DescriptorFor<T>(),
                data,
                metadata,
                cancellationToken).ConfigureAwait(false);
        }
        finally
        {
            gate.Release();
        }
    }

    public static async ValueTask<SaveReadResult<T>> ReadAsync<T>(
        int slotIndex,
        CancellationToken cancellationToken = default)
        where T : class, new()
    {
        ValidateSlotIndex(slotIndex);

        var gate = SlotLock(slotIndex);
        await gate.WaitAsync(cancellationToken).ConfigureAwait(false);
        try
        {
            cancellationToken.ThrowIfCancellationRequested();
            var descriptor = DescriptorFor<T>();
            NativeSaveResult read = await StartReadNativeOperation(slotIndex)
                .WaitAsync(cancellationToken)
                .ConfigureAwait(false);
            if (!read.Exists)
                return SaveReadResult<T>.Missing;

            RequireSaveSchemaV1(read.SchemaVersion);
            var data = descriptor.Codec.Decode(read.Bytes);
            return new SaveReadResult<T>(true, data, SaveSchemaV1);
        }
        finally
        {
            gate.Release();
        }
    }

    public static async ValueTask<T> ReadOrDefaultAsync<T>(
        int slotIndex,
        CancellationToken cancellationToken = default)
        where T : class, new()
    {
        var result = await ReadAsync<T>(slotIndex, cancellationToken).ConfigureAwait(false);
        return result.Exists ? result.Data! : new T();
    }

    public static async ValueTask<IReadOnlyList<SaveSlotInfo>> ListSlotsAsync(
        CancellationToken cancellationToken = default)
    {
        cancellationToken.ThrowIfCancellationRequested();
        NativeSaveResult result = await StartListNativeOperation()
            .WaitAsync(cancellationToken)
            .ConfigureAwait(false);
        byte[] bytes = result.Bytes;
        if (bytes.Length == 0)
            return Array.Empty<SaveSlotInfo>();

        var nativeSlots = DecodeNativeSlotInfos(bytes);
        var slots = new SaveSlotInfo[nativeSlots.Length];
        for (int i = 0; i < nativeSlots.Length; i++)
            slots[i] = nativeSlots[i].ToPublic();

        return slots;
    }

    public static async ValueTask<bool> ExistsAsync(
        int slotIndex,
        CancellationToken cancellationToken = default)
    {
        ValidateSlotIndex(slotIndex);

        var gate = SlotLock(slotIndex);
        await gate.WaitAsync(cancellationToken).ConfigureAwait(false);
        try
        {
            cancellationToken.ThrowIfCancellationRequested();
            NativeSaveResult result = await StartExistsNativeOperation(slotIndex)
                .WaitAsync(cancellationToken)
                .ConfigureAwait(false);
            return result.BoolValue;
        }
        finally
        {
            gate.Release();
        }
    }

    public static async ValueTask DeleteSlotAsync(
        int slotIndex,
        CancellationToken cancellationToken = default)
    {
        ValidateSlotIndex(slotIndex);

        var gate = SlotLock(slotIndex);
        await gate.WaitAsync(cancellationToken).ConfigureAwait(false);
        try
        {
            cancellationToken.ThrowIfCancellationRequested();
            await StartDeleteNativeOperation(slotIndex)
                .WaitAsync(cancellationToken)
                .ConfigureAwait(false);
        }
        finally
        {
            gate.Release();
        }
    }

    public static void ConfigureAutoSave<T>(AutoSaveConfig<T>? config) where T : class, new()
    {
        if (config is not null)
        {
            ValidateSlotIndex(config.SlotIndex);
            if (!float.IsFinite(config.IntervalSeconds) || config.IntervalSeconds <= 0f)
                throw new ArgumentOutOfRangeException(nameof(config.IntervalSeconds));
            ArgumentNullException.ThrowIfNull(config.DataFactory);
        }

        lock (AutoSaveGate)
        {
            s_autoSaveRunner = config is null ? null : new AutoSaveRunner<T>(config);
            s_autoSaveElapsed = 0f;
        }
    }

    internal static void TickAutoSave(float deltaSeconds)
    {
        RuntimeReferenceGuards.RequireNonNegative(deltaSeconds, nameof(deltaSeconds));

        IAutoSaveRunner runner;
        lock (AutoSaveGate)
        {
            if (s_autoSaveRunner is null)
                return;

            s_autoSaveElapsed += Math.Max(0f, deltaSeconds);
            if (s_autoSaveElapsed < s_autoSaveRunner.IntervalSeconds)
                return;

            s_autoSaveElapsed = 0f;
            runner = s_autoSaveRunner;
        }

        var gate = SlotLock(runner.SlotIndex);
        if (!gate.Wait(0))
            return;

        bool releaseGate = true;
        try
        {
            runner.StartWrite(gate);
            releaseGate = false;
        }
        finally
        {
            if (releaseGate)
                gate.Release();
        }
    }

    internal static void TickAsyncOperations()
    {
        foreach (NativeSaveOperation operation in PendingNativeOperations.Values.ToArray())
            operation.TryComplete();
    }

    internal static void TrackTypeForPlayExit<T>() where T : class, new()
    {
        PersistenceRegistry.RegisterGameplayReset(ClearDescriptorForPlayExit<T>);
    }

    internal static void ResetForPlayExit()
    {
        lock (AutoSaveGate)
        {
            s_autoSaveRunner = null;
            s_autoSaveElapsed = 0f;
        }

        foreach ((ulong handle, NativeSaveOperation operation) in PendingNativeOperations.ToArray())
        {
            if (PendingNativeOperations.TryRemove(handle, out NativeSaveOperation? removed) &&
                ReferenceEquals(removed, operation))
            {
                operation.AbandonForPlayExit();
            }
        }
        SlotLocks.Clear();
    }

    private static void ClearDescriptorForPlayExit<T>() where T : class, new()
    {
        SaveSlot<T>.Descriptor = null;
    }

    private static SaveDescriptor<T> DescriptorFor<T>() where T : class, new()
    {
        return SaveSlot<T>.Descriptor
            ?? new SaveDescriptor<T>(PersistenceRegistry.GetSave<T>());
    }

    private static SemaphoreSlim SlotLock(int slotIndex)
    {
        return SlotLocks.GetOrAdd(slotIndex, static _ => new SemaphoreSlim(1, 1));
    }

    private static void ValidateSlotIndex(int slotIndex)
    {
        if (slotIndex < 0)
            throw new ArgumentOutOfRangeException(nameof(slotIndex));
    }

}
