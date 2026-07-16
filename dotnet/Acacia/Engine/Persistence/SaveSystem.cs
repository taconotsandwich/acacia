using System.Collections.Concurrent;
using System.Runtime.InteropServices;
using System.Text.Json;
using System.Text.Json.Serialization;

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

public static class SaveSystem
{
    private static readonly ConcurrentDictionary<int, SemaphoreSlim> SlotLocks = new();
    private static readonly ConcurrentDictionary<ulong, NativeSaveOperation> PendingNativeOperations = new();
    private static readonly object AutoSaveGate = new();
    private static IAutoSaveRunner? s_autoSaveRunner;
    private static float s_autoSaveElapsed;

    public static void Register<T>(
        int currentSchemaVersion,
        IReadOnlyList<SaveMigration>? migrations = null)
        where T : class, new()
    {
        if (currentSchemaVersion < 1)
            throw new ArgumentOutOfRangeException(nameof(currentSchemaVersion));

        SaveSlot<T>.Descriptor = SaveDescriptor<T>.Create(
            currentSchemaVersion,
            migrations,
            PersistenceRegistry.GetSave<T>());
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
            WriteEncoded(slotIndex, descriptor.CurrentSchemaVersion, encoded, metadata);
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

            byte[] bytes = ApplyMigrations(
                read.Bytes,
                read.SchemaVersion,
                descriptor,
                out int effectiveVersion,
                out bool migrated);
            if (migrated)
            {
                SaveMetadata? metadata = MetadataForSlot(slotIndex);
                WriteEncoded(slotIndex, effectiveVersion, bytes, metadata);
            }

            var data = descriptor.Codec.Decode(bytes);
            return new SaveReadResult<T>(true, data, effectiveVersion);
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
            byte[] bytes = read.Bytes;
            bool exists = read.Exists;
            if (!exists)
                return SaveReadResult<T>.Missing;

            int schemaVersion = read.SchemaVersion;
            bytes = ApplyMigrations(
                bytes,
                schemaVersion,
                descriptor,
                out int effectiveVersion,
                out bool migrated);
            if (migrated)
            {
                SaveMetadata? metadata = await MetadataForSlotAsync(slotIndex, cancellationToken)
                    .ConfigureAwait(false);
                await WriteEncodedCoreAsync(slotIndex, effectiveVersion, bytes, metadata, cancellationToken)
                    .ConfigureAwait(false);
            }

            var data = descriptor.Codec.Decode(bytes);
            return new SaveReadResult<T>(true, data, effectiveVersion);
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
            ?? SaveDescriptor<T>.Create(1, null, PersistenceRegistry.GetSave<T>());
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

    private static async ValueTask WriteObjectCoreAsync<T>(
        int slotIndex,
        SaveDescriptor<T> descriptor,
        T data,
        SaveMetadata? metadata,
        CancellationToken cancellationToken)
        where T : class, new()
    {
        byte[] encoded = descriptor.Codec.Encode(data);
        await WriteEncodedCoreAsync(slotIndex, descriptor.CurrentSchemaVersion, encoded, metadata, cancellationToken)
            .ConfigureAwait(false);
    }

    private static async ValueTask WriteEncodedCoreAsync(
        int slotIndex,
        int schemaVersion,
        byte[] encoded,
        SaveMetadata? metadata,
        CancellationToken cancellationToken)
    {
        await StartWriteNativeOperation(slotIndex, schemaVersion, encoded, metadata)
            .WaitAsync(cancellationToken)
            .ConfigureAwait(false);
    }

    private static unsafe void WriteEncoded(
        int slotIndex,
        int schemaVersion,
        byte[] encoded,
        SaveMetadata? metadata)
    {
        using var nativeMetadata = new NativeMetadata(metadata?.ToNativeDictionary());

        fixed (byte* dataPtr = encoded)
        {
            StatusCode status = global::Acacia.Engine.NativeMethods.acacia_save_write(
                (uint)slotIndex,
                (uint)schemaVersion,
                encoded.Length == 0 ? IntPtr.Zero : (IntPtr)dataPtr,
                (uint)encoded.Length,
                nativeMetadata.Keys,
                nativeMetadata.Values,
                nativeMetadata.Count);
            ThrowIfFailed(status, "Failed to write save slot");
        }
    }

    private static SaveMetadata? MetadataForSlot(int slotIndex)
    {
        byte[] bytes = ListSlotsNative();
        if (bytes.Length == 0)
            return null;

        uint nativeSlotIndex = checked((uint)slotIndex);
        foreach (var slot in DecodeNativeSlotInfos(bytes))
        {
            if (slot.SlotIndex != nativeSlotIndex)
                continue;

            if (slot.Metadata is null || slot.Metadata.Count == 0)
                return null;

            var metadata = new SaveMetadata();
            foreach (var pair in slot.Metadata)
                metadata[pair.Key] = pair.Value;
            return metadata;
        }

        return null;
    }

    private static unsafe NativeSaveResult ReadNative(int slotIndex)
    {
        uint required = 0;
        uint schemaVersion = 0;
        StatusCode status = global::Acacia.Engine.NativeMethods.acacia_save_read(
            (uint)slotIndex,
            IntPtr.Zero,
            0,
            (nint)(&required),
            (nint)(&schemaVersion));

        if (status == StatusCode.ComponentNotFound)
        {
            global::Acacia.Engine.NativeMethods.acacia_clear_error();
            return NativeSaveResult.Missing;
        }
        ThrowIfFailed(status, "Failed to read save slot");

        if (required == 0)
        {
            return new NativeSaveResult(
                true,
                Array.Empty<byte>(),
                checked((int)schemaVersion),
                false);
        }

        byte[] bytes;
        while (true)
        {
            bytes = new byte[checked((int)required)];
            uint capacity = checked((uint)bytes.Length);
            fixed (byte* ptr = bytes)
            {
                status = global::Acacia.Engine.NativeMethods.acacia_save_read(
                    (uint)slotIndex,
                    (IntPtr)ptr,
                    capacity,
                    (nint)(&required),
                    (nint)(&schemaVersion));
            }

            if (status == StatusCode.ComponentNotFound)
            {
                global::Acacia.Engine.NativeMethods.acacia_clear_error();
                return NativeSaveResult.Missing;
            }
            ThrowIfFailed(status, "Failed to read save slot");

            if (required <= capacity)
                break;
        }

        if (required < bytes.Length)
            Array.Resize(ref bytes, checked((int)required));

        return new NativeSaveResult(
            true,
            bytes,
            checked((int)schemaVersion),
            false);
    }

    private static unsafe byte[] ListSlotsNative()
    {
        uint required = 0;
        StatusCode status = global::Acacia.Engine.NativeMethods.acacia_save_list_slots(
            IntPtr.Zero,
            0,
            (nint)(&required));
        ThrowIfFailed(status, "Failed to list save slots");
        if (required == 0)
            return Array.Empty<byte>();

        byte[] bytes;
        while (true)
        {
            bytes = new byte[checked((int)required)];
            uint capacity = checked((uint)bytes.Length);
            fixed (byte* ptr = bytes)
            {
                status = global::Acacia.Engine.NativeMethods.acacia_save_list_slots(
                    (IntPtr)ptr,
                    capacity,
                    (nint)(&required));
            }
            ThrowIfFailed(status, "Failed to list save slots");

            if (required <= capacity)
                break;
        }

        if (required < bytes.Length)
            Array.Resize(ref bytes, checked((int)required));

        return bytes;
    }

    private static async ValueTask<SaveMetadata?> MetadataForSlotAsync(
        int slotIndex,
        CancellationToken cancellationToken)
    {
        NativeSaveResult result = await StartListNativeOperation()
            .WaitAsync(cancellationToken)
            .ConfigureAwait(false);
        byte[] bytes = result.Bytes;
        if (bytes.Length == 0)
            return null;

        uint nativeSlotIndex = checked((uint)slotIndex);
        foreach (var slot in DecodeNativeSlotInfos(bytes))
        {
            if (slot.SlotIndex != nativeSlotIndex)
                continue;

            if (slot.Metadata is null || slot.Metadata.Count == 0)
                return null;

            var metadata = new SaveMetadata();
            foreach (var pair in slot.Metadata)
                metadata[pair.Key] = pair.Value;
            return metadata;
        }

        return null;
    }

    private static unsafe NativeSaveOperation StartWriteNativeOperation(
        int slotIndex,
        int schemaVersion,
        byte[] encoded,
        SaveMetadata? metadata,
        Action? onFinished = null)
    {
        using var nativeMetadata = new NativeMetadata(metadata?.ToNativeDictionary());

        fixed (byte* dataPtr = encoded)
        {
            ulong handle = global::Acacia.Engine.NativeMethods.acacia_save_write_async(
                (uint)slotIndex,
                (uint)schemaVersion,
                encoded.Length == 0 ? IntPtr.Zero : (IntPtr)dataPtr,
                (uint)encoded.Length,
                nativeMetadata.Keys,
                nativeMetadata.Values,
                nativeMetadata.Count);
            return TrackNativeOperation(handle, "Failed to start async save slot write", onFinished);
        }
    }

    private static NativeSaveOperation StartReadNativeOperation(int slotIndex)
    {
        ulong handle = global::Acacia.Engine.NativeMethods.acacia_save_read_async((uint)slotIndex);
        return TrackNativeOperation(handle, "Failed to start async save slot read");
    }

    private static NativeSaveOperation StartListNativeOperation()
    {
        ulong handle = global::Acacia.Engine.NativeMethods.acacia_save_list_slots_async();
        return TrackNativeOperation(handle, "Failed to start async save slot listing");
    }

    private static NativeSaveOperation StartExistsNativeOperation(int slotIndex)
    {
        ulong handle = global::Acacia.Engine.NativeMethods.acacia_save_exists_async((uint)slotIndex);
        return TrackNativeOperation(handle, "Failed to start async save slot existence check");
    }

    private static NativeSaveOperation StartDeleteNativeOperation(int slotIndex)
    {
        ulong handle = global::Acacia.Engine.NativeMethods.acacia_save_delete_async((uint)slotIndex);
        return TrackNativeOperation(handle, "Failed to start async save slot deletion");
    }

    private static NativeSaveOperation TrackNativeOperation(
        ulong handle,
        string message,
        Action? onFinished = null)
    {
        if (handle == 0)
            throw new InvalidOperationException(global::Acacia.Engine.NativeErrors.Describe(message));

        var operation = new NativeSaveOperation(handle, onFinished);
        if (!PendingNativeOperations.TryAdd(handle, operation))
        {
            _ = global::Acacia.Engine.NativeMethods.acacia_save_async_dispose(handle);
            throw new InvalidOperationException("Save async operation handle collision.");
        }

        return operation;
    }

    private static byte[] ApplyMigrations<T>(
        byte[] bytes,
        int storedSchemaVersion,
        SaveDescriptor<T> descriptor,
        out int effectiveVersion,
        out bool migrated)
        where T : class, new()
    {
        if (storedSchemaVersion > descriptor.CurrentSchemaVersion)
            throw new InvalidOperationException(
                $"Save schema version {storedSchemaVersion} is newer than registered version {descriptor.CurrentSchemaVersion}.");

        int version = storedSchemaVersion;
        migrated = false;
        while (version < descriptor.CurrentSchemaVersion)
        {
            if (!descriptor.MigrationsByFromVersion.TryGetValue(version, out var migration))
                throw new InvalidOperationException(
                    $"Missing save migration from schema version {version} to {version + 1}.");

            var context = new SaveMigrationContext(bytes);
            migration.Migrate(context);
            bytes = context.ToBytes();
            version = migration.ToVersion;
            migrated = true;
        }

        effectiveVersion = version;
        return bytes;
    }

    private static NativeSaveSlotInfo[] DecodeNativeSlotInfos(byte[] bytes)
    {
        return JsonSerializer.Deserialize<NativeSaveSlotInfo[]>(bytes)
            ?? Array.Empty<NativeSaveSlotInfo>();
    }

    private readonly record struct NativeSaveResult(
        bool Exists,
        byte[] Bytes,
        int SchemaVersion,
        bool BoolValue)
    {
        public static NativeSaveResult Missing { get; } =
            new(false, Array.Empty<byte>(), 0, false);
    }

    private sealed class NativeSaveOperation
    {
        private readonly object _gate = new();
        private readonly TaskCompletionSource<NativeSaveResult> _completion =
            new(TaskCreationOptions.RunContinuationsAsynchronously);
        private Action? _onFinished;
        private bool _terminal;
        private bool _abandoned;

        public NativeSaveOperation(ulong handle, Action? onFinished)
        {
            Handle = handle;
            _onFinished = onFinished;
        }

        public ulong Handle { get; }

        public async ValueTask<NativeSaveResult> WaitAsync(CancellationToken cancellationToken)
        {
            try
            {
                return await _completion.Task.WaitAsync(cancellationToken).ConfigureAwait(false);
            }
            catch
            {
                bool dispose;
                lock (_gate)
                {
                    dispose = !_terminal;
                    _terminal = true;
                    _abandoned = true;
                    _onFinished = null;
                }
                if (dispose)
                {
                    PendingNativeOperations.TryRemove(Handle, out _);
                    _ = global::Acacia.Engine.NativeMethods.acacia_save_async_dispose(Handle);
                }
                throw;
            }
        }

        public void TryComplete()
        {
            lock (_gate)
            {
                if (_terminal || _abandoned)
                    return;
            }
            if (!ReadNativeBoolByte(
                    global::Acacia.Engine.NativeMethods.acacia_save_async_is_complete(Handle),
                    "save async completion"))
            {
                return;
            }

            lock (_gate)
            {
                if (_terminal || _abandoned)
                    return;
                _terminal = true;
            }

            try
            {
                _completion.TrySetResult(TakeResult());
            }
            catch (Exception ex)
            {
                _completion.TrySetException(ex);
            }
            finally
            {
                PendingNativeOperations.TryRemove(Handle, out _);
                Action? onFinished;
                lock (_gate)
                {
                    onFinished = _abandoned ? null : _onFinished;
                    _onFinished = null;
                }
                onFinished?.Invoke();
            }
        }

        public void AbandonForPlayExit()
        {
            lock (_gate)
            {
                _abandoned = true;
                _onFinished = null;
                _terminal = true;
            }
        }

        public void ObserveFaults()
        {
            _completion.Task.ContinueWith(
                static task => _ = task.Exception,
                CancellationToken.None,
                TaskContinuationOptions.OnlyOnFaulted | TaskContinuationOptions.ExecuteSynchronously,
                TaskScheduler.Default);
        }

        private unsafe NativeSaveResult TakeResult()
        {
            uint required = 0;
            uint schemaVersion = 0;
            byte boolValue = 0;
            StatusCode status = global::Acacia.Engine.NativeMethods.acacia_save_async_take(
                Handle,
                IntPtr.Zero,
                0,
                (IntPtr)(&required),
                (IntPtr)(&schemaVersion),
                (IntPtr)(&boolValue));

            if (status == StatusCode.ComponentNotFound)
            {
                global::Acacia.Engine.NativeMethods.acacia_clear_error();
                return NativeSaveResult.Missing;
            }
            if (status != StatusCode.Ok)
                throw new InvalidOperationException(
                    global::Acacia.Engine.NativeErrors.Describe("Failed to take save async result", status));

            if (required == 0)
            {
                return new NativeSaveResult(
                    true,
                    Array.Empty<byte>(),
                    checked((int)schemaVersion),
                    ReadNativeBoolByte(boolValue, "save async result"));
            }

            var bytes = new byte[required];
            fixed (byte* ptr = bytes)
            {
                status = global::Acacia.Engine.NativeMethods.acacia_save_async_take(
                    Handle,
                    (IntPtr)ptr,
                    required,
                    (IntPtr)(&required),
                    (IntPtr)(&schemaVersion),
                    (IntPtr)(&boolValue));
            }

            if (status == StatusCode.ComponentNotFound)
            {
                global::Acacia.Engine.NativeMethods.acacia_clear_error();
                return NativeSaveResult.Missing;
            }
            if (status != StatusCode.Ok)
                throw new InvalidOperationException(
                    global::Acacia.Engine.NativeErrors.Describe("Failed to take save async result", status));

            if (required < bytes.Length)
                Array.Resize(ref bytes, checked((int)required));

            return new NativeSaveResult(
                true,
                bytes,
                checked((int)schemaVersion),
                ReadNativeBoolByte(boolValue, "save async result"));
        }
    }

    private interface IAutoSaveRunner
    {
        int SlotIndex { get; }
        float IntervalSeconds { get; }
        void StartWrite(SemaphoreSlim slotGate);
    }

    private sealed class AutoSaveRunner<T> : IAutoSaveRunner where T : class, new()
    {
        private readonly AutoSaveConfig<T> _config;

        public AutoSaveRunner(AutoSaveConfig<T> config)
        {
            _config = config;
        }

        public int SlotIndex => _config.SlotIndex;
        public float IntervalSeconds => _config.IntervalSeconds;

        public void StartWrite(SemaphoreSlim slotGate)
        {
            T data = _config.DataFactory();
            ArgumentNullException.ThrowIfNull(data);
            SaveMetadata? metadata = _config.MetadataFactory?.Invoke();
            var descriptor = DescriptorFor<T>();
            byte[] encoded = descriptor.Codec.Encode(data);
            NativeSaveOperation operation = StartWriteNativeOperation(
                _config.SlotIndex,
                descriptor.CurrentSchemaVersion,
                encoded,
                metadata,
                () => slotGate.Release());
            operation.ObserveFaults();
        }
    }

    private sealed class SaveDescriptor<T> where T : class, new()
    {
        private SaveDescriptor(
            int currentSchemaVersion,
            IReadOnlyDictionary<int, SaveMigration> migrationsByFromVersion,
            PersistenceRegistry.SaveEntry<T> codec)
        {
            CurrentSchemaVersion = currentSchemaVersion;
            MigrationsByFromVersion = migrationsByFromVersion;
            Codec = codec;
        }

        public int CurrentSchemaVersion { get; }
        public IReadOnlyDictionary<int, SaveMigration> MigrationsByFromVersion { get; }
        public PersistenceRegistry.SaveEntry<T> Codec { get; }

        public static SaveDescriptor<T> Create(
            int currentSchemaVersion,
            IReadOnlyList<SaveMigration>? migrations,
            PersistenceRegistry.SaveEntry<T> codec)
        {
            var byVersion = new Dictionary<int, SaveMigration>();
            if (migrations is not null)
            {
                foreach (var migration in migrations)
                {
                    if (migration.FromVersion < 1)
                    {
                        throw new ArgumentException(
                            "Save migrations must start at schema version 1 or newer.",
                            nameof(migrations));
                    }
                    if (migration.ToVersion != migration.FromVersion + 1)
                    {
                        throw new ArgumentException(
                            "Save migrations must advance by exactly one schema version.",
                            nameof(migrations));
                    }
                    if (migration.ToVersion > currentSchemaVersion)
                    {
                        throw new ArgumentException(
                            "Save migrations cannot target a schema version newer than the registered version.",
                            nameof(migrations));
                    }
                    if (!byVersion.TryAdd(migration.FromVersion, migration))
                    {
                        throw new ArgumentException(
                            $"Duplicate save migration from schema version {migration.FromVersion}.",
                            nameof(migrations));
                    }
                }
            }

            return new SaveDescriptor<T>(currentSchemaVersion, byVersion, codec);
        }
    }

    private static class SaveSlot<T> where T : class, new()
    {
        internal static SaveDescriptor<T>? Descriptor;
    }

    private sealed class NativeMetadata : IDisposable
    {
        private readonly List<IntPtr> _allocatedStrings = new();

        public NativeMetadata(IReadOnlyDictionary<string, string>? metadata)
        {
            if (metadata is null || metadata.Count == 0)
            {
                Keys = IntPtr.Zero;
                Values = IntPtr.Zero;
                Count = 0;
                return;
            }

            Count = (uint)metadata.Count;
            Keys = Marshal.AllocCoTaskMem(IntPtr.Size * metadata.Count);
            Values = Marshal.AllocCoTaskMem(IntPtr.Size * metadata.Count);

            int index = 0;
            foreach (var pair in metadata)
            {
                IntPtr key = Marshal.StringToCoTaskMemUTF8(pair.Key);
                IntPtr value = Marshal.StringToCoTaskMemUTF8(pair.Value);
                _allocatedStrings.Add(key);
                _allocatedStrings.Add(value);

                Marshal.WriteIntPtr(Keys, index * IntPtr.Size, key);
                Marshal.WriteIntPtr(Values, index * IntPtr.Size, value);
                index++;
            }
        }

        public IntPtr Keys { get; }
        public IntPtr Values { get; }
        public uint Count { get; }

        public void Dispose()
        {
            foreach (IntPtr ptr in _allocatedStrings)
                Marshal.FreeCoTaskMem(ptr);
            if (Keys != IntPtr.Zero)
                Marshal.FreeCoTaskMem(Keys);
            if (Values != IntPtr.Zero)
                Marshal.FreeCoTaskMem(Values);
        }
    }

    private sealed class NativeSaveSlotInfo
    {
        [JsonPropertyName("slot_index")]
        public uint SlotIndex { get; set; }

        [JsonPropertyName("schema_version")]
        public uint SchemaVersion { get; set; }

        [JsonPropertyName("timestamp_unix_seconds")]
        public long TimestampUnixSeconds { get; set; }

        [JsonPropertyName("playtime_seconds")]
        public double? PlaytimeSeconds { get; set; }

        [JsonPropertyName("thumbnail_path")]
        public string? ThumbnailPath { get; set; }

        [JsonPropertyName("metadata")]
        public Dictionary<string, string>? Metadata { get; set; }

        public SaveSlotInfo ToPublic()
        {
            if (SchemaVersion == 0)
                throw new InvalidDataException("Save slot schema version must be positive.");
            if (PlaytimeSeconds.HasValue &&
                (!double.IsFinite(PlaytimeSeconds.Value) ||
                 PlaytimeSeconds.Value < 0.0 ||
                 PlaytimeSeconds.Value > float.MaxValue))
            {
                throw new InvalidDataException("Save slot playtime must be finite and non-negative.");
            }
            if (ThumbnailPath is not null)
                RuntimeReferenceGuards.RequireName(ThumbnailPath, nameof(ThumbnailPath));
            var metadata = new Dictionary<string, string>(StringComparer.Ordinal);
            if (Metadata is not null)
            {
                foreach (var pair in Metadata)
                {
                    RuntimeReferenceGuards.RequireName(pair.Key, nameof(pair.Key));
                    ArgumentNullException.ThrowIfNull(pair.Value);
                    metadata[pair.Key] = pair.Value;
                }
            }
            var timestamp = DateTimeOffset
                .FromUnixTimeSeconds(TimestampUnixSeconds)
                .UtcDateTime;
            return new SaveSlotInfo(
                checked((int)SlotIndex),
                timestamp,
                checked((int)SchemaVersion),
                PlaytimeSeconds.HasValue ? (float)PlaytimeSeconds.Value : null,
                ThumbnailPath,
                metadata);
        }
    }

    private static bool ReadNativeBoolByte(byte value, string name)
    {
        if (value > 1)
            throw new InvalidOperationException($"{name} returned invalid boolean byte {value}.");
        return value != 0;
    }

    private static void ThrowIfFailed(StatusCode status, string message)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(global::Acacia.Engine.NativeErrors.Describe(message, status));
    }

    private static bool IsStorageStatusException(Exception ex)
    {
        return ex is InvalidOperationException
            or IOException
            or InvalidDataException
            or JsonException
            or NotSupportedException
            or UnauthorizedAccessException;
    }
}
