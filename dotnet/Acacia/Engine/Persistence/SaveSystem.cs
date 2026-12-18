using System.Runtime.InteropServices;
using System.Text.Json;
using System.Text.Json.Serialization;
using Acacia.Engine.CompilerServices;
using Acacia.Engine.Serialization;

namespace Acacia.Engine.Persistence;

public static partial class SaveSystem
{
    private static readonly object AutoSaveGate = new();
    private static IAutoSaveRunner? _autoSaveRunner;
    private static float _autoSaveElapsed;
    private static NativeSaveOperation? _autoSaveWrite;

    public static void Register<T>()
        where T : class, new()
    {
        _ = PersistenceRegistry.GetSave<T>();
    }

    public static void Write<T>(int slotIndex, T data, SaveMetadata? metadata = null)
        where T : class, new()
    {
        ArgumentNullException.ThrowIfNull(data);
        ValidateSlotIndex(slotIndex);
        WriteEncoded(slotIndex, Encode(data), metadata);
    }

    public static SaveReadResult<T> Read<T>(int slotIndex)
        where T : class, new()
    {
        ValidateSlotIndex(slotIndex);
        _ = PersistenceRegistry.GetSave<T>();
        return ToReadResult<T>(ReadNative(slotIndex));
    }

    public static T ReadOrDefault<T>(int slotIndex)
        where T : class, new()
    {
        return DataOrDefault(Read<T>(slotIndex));
    }

    public static IReadOnlyList<SaveSlotInfo> ListSlots()
    {
        return ToSlotInfos(ListSlotsNative());
    }

    public static unsafe bool Exists(int slotIndex)
    {
        ValidateSlotIndex(slotIndex);

        byte exists = 0;
        StatusCode status = global::Acacia.Engine.NativeMethods.acacia_save_exists((uint)slotIndex, (nint)(&exists));
        ThrowIfFailed(status, "Failed to check save slot existence");
        return ReadNativeBoolByte(exists, "save slot existence");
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

        StatusCode status = global::Acacia.Engine.NativeMethods.acacia_save_delete_slot((uint)slotIndex);
        ThrowIfFailed(status, "Failed to delete save slot");
    }

    // The async members run on the store's worker in the order they start, after every earlier
    // async operation on the same slot, from C# or Rust. Each awaitable finishes on the script
    // thread in the frame its operation does, whichever thread awaits it; a call that cannot
    // start throws here, and one that fails throws from the await. A cancelled token stops the
    // awaiting code from resuming and leaves the operation running.

    public static AcaciaAwaitable WriteAsync<T>(
        int slotIndex,
        T data,
        SaveMetadata? metadata = null,
        CancellationToken cancellationToken = default
    )
        where T : class, new()
    {
        ArgumentNullException.ThrowIfNull(data);
        ValidateSlotIndex(slotIndex);
        cancellationToken.ThrowIfCancellationRequested();
        return StartWriteNativeOperation(slotIndex, Encode(data), metadata).Awaitable(cancellationToken);
    }

    public static AcaciaAwaitable<SaveReadResult<T>> ReadAsync<T>(
        int slotIndex,
        CancellationToken cancellationToken = default
    )
        where T : class, new()
    {
        ValidateSlotIndex(slotIndex);
        cancellationToken.ThrowIfCancellationRequested();
        _ = PersistenceRegistry.GetSave<T>();
        return StartReadNativeOperation(slotIndex).Awaitable(ToReadResult<T>, cancellationToken);
    }

    public static AcaciaAwaitable<T> ReadOrDefaultAsync<T>(int slotIndex, CancellationToken cancellationToken = default)
        where T : class, new()
    {
        ValidateSlotIndex(slotIndex);
        cancellationToken.ThrowIfCancellationRequested();
        _ = PersistenceRegistry.GetSave<T>();
        return StartReadNativeOperation(slotIndex)
            .Awaitable(static read => DataOrDefault(ToReadResult<T>(read)), cancellationToken);
    }

    public static AcaciaAwaitable<IReadOnlyList<SaveSlotInfo>> ListSlotsAsync(
        CancellationToken cancellationToken = default
    )
    {
        return ListSlotsAsync(static slots => slots, cancellationToken);
    }

    public static AcaciaAwaitable<bool> ExistsAsync(int slotIndex, CancellationToken cancellationToken = default)
    {
        ValidateSlotIndex(slotIndex);
        cancellationToken.ThrowIfCancellationRequested();
        return StartExistsNativeOperation(slotIndex).Awaitable(static result => result.BoolValue, cancellationToken);
    }

    public static AcaciaAwaitable DeleteSlotAsync(int slotIndex, CancellationToken cancellationToken = default)
    {
        ValidateSlotIndex(slotIndex);
        cancellationToken.ThrowIfCancellationRequested();
        return StartDeleteNativeOperation(slotIndex).Awaitable(cancellationToken);
    }

    public static void ConfigureAutoSave<T>(AutoSaveConfig<T>? config)
        where T : class, new()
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
            _autoSaveRunner = config is null ? null : new AutoSaveRunner<T>(config);
            _autoSaveElapsed = 0f;
        }
    }

    /// <summary>
    /// List the occupied slots on the store's worker, and hand back what <paramref name="select"/>
    /// makes of them, as <see cref="ListSlotsAsync(CancellationToken)"/> does.
    /// </summary>
    internal static AcaciaAwaitable<TResult> ListSlotsAsync<TResult>(
        Func<IReadOnlyList<SaveSlotInfo>, TResult> select,
        CancellationToken cancellationToken
    )
    {
        cancellationToken.ThrowIfCancellationRequested();
        return StartListNativeOperation().Awaitable(read => select(ToSlotInfos(read.Bytes)), cancellationToken);
    }

    // Like the store's own auto-save: while a write it started is still running, time does not
    // count toward the next one.
    internal static void TickAutoSave(float deltaSeconds)
    {
        RuntimeReferenceGuards.RequireNonNegative(deltaSeconds, nameof(deltaSeconds));

        IAutoSaveRunner runner;
        lock (AutoSaveGate)
        {
            if (_autoSaveWrite is { IsCompleted: false })
                return;
            _autoSaveWrite = null;
            if (_autoSaveRunner is null)
                return;

            _autoSaveElapsed += Math.Max(0f, deltaSeconds);
            if (_autoSaveElapsed < _autoSaveRunner.IntervalSeconds)
                return;

            _autoSaveElapsed = 0f;
            runner = _autoSaveRunner;
        }

        NativeSaveOperation write = runner.StartWrite();
        lock (AutoSaveGate)
            _autoSaveWrite = write;
    }

    internal static void ResetForPlayExit()
    {
        lock (AutoSaveGate)
        {
            _autoSaveRunner = null;
            _autoSaveElapsed = 0f;
            _autoSaveWrite = null;
        }

        NativeSaveOperation.ForgetAll();
    }

    internal static byte[] Encode<T>(T data)
        where T : class, new()
    {
        _ = PersistenceRegistry.GetSave<T>();
        return TreeSerializer.Write(data);
    }

    // Strict: a stored key the type no longer has, a value of the wrong type or an unknown enum
    // name throws a TreeValueException naming its path. A missing key keeps the initializer.
    internal static T Decode<T>(ReadOnlySpan<byte> bytes)
        where T : class, new()
    {
        _ = PersistenceRegistry.GetSave<T>();
        return TreeSerializer.Read<T>(bytes, TreeLoadMode.Strict);
    }

    private static void ValidateSlotIndex(int slotIndex)
    {
        if (slotIndex < 0)
            throw new ArgumentOutOfRangeException(nameof(slotIndex));
    }

    private static SaveReadResult<T> ToReadResult<T>(NativeSaveResult read)
        where T : class, new()
    {
        if (!read.Exists)
            return SaveReadResult<T>.Missing;

        RequireSaveSchema(read.SchemaVersion);
        return new SaveReadResult<T>(true, Decode<T>(read.Bytes), SaveSchema);
    }

    private static T DataOrDefault<T>(SaveReadResult<T> result)
        where T : class, new()
    {
        return result.Exists ? result.Data! : new T();
    }

    private static IReadOnlyList<SaveSlotInfo> ToSlotInfos(byte[] bytes)
    {
        if (bytes.Length == 0)
            return Array.Empty<SaveSlotInfo>();

        var nativeSlots = DecodeNativeSlotInfos(bytes);
        var slots = new SaveSlotInfo[nativeSlots.Length];
        for (int i = 0; i < nativeSlots.Length; i++)
            slots[i] = nativeSlots[i].ToPublic();

        return slots;
    }

    private static unsafe void WriteEncoded(int slotIndex, byte[] encoded, SaveMetadata? metadata)
    {
        using var nativeMetadata = new NativeMetadata(metadata?.ToNativeDictionary());

        fixed (byte* dataPtr = encoded)
        {
            StatusCode status = global::Acacia.Engine.NativeMethods.acacia_save_write(
                (uint)slotIndex,
                encoded.Length == 0 ? IntPtr.Zero : (IntPtr)dataPtr,
                (uint)encoded.Length,
                nativeMetadata.Keys,
                nativeMetadata.Values,
                nativeMetadata.Count
            );
            ThrowIfFailed(status, "Failed to write save slot");
        }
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
            (nint)(&schemaVersion)
        );

        if (status == StatusCode.ComponentNotFound)
        {
            global::Acacia.Engine.NativeMethods.acacia_error_clear();
            return NativeSaveResult.Missing;
        }
        ThrowIfFailed(status, "Failed to read save slot");

        if (required == 0)
        {
            return new NativeSaveResult(true, Array.Empty<byte>(), checked((int)schemaVersion), false);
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
                    (nint)(&schemaVersion)
                );
            }

            if (status == StatusCode.ComponentNotFound)
            {
                global::Acacia.Engine.NativeMethods.acacia_error_clear();
                return NativeSaveResult.Missing;
            }
            ThrowIfFailed(status, "Failed to read save slot");

            if (required <= capacity)
                break;
        }

        if (required < bytes.Length)
            Array.Resize(ref bytes, checked((int)required));

        return new NativeSaveResult(true, bytes, checked((int)schemaVersion), false);
    }

    private static unsafe byte[] ListSlotsNative()
    {
        uint required = 0;
        StatusCode status = global::Acacia.Engine.NativeMethods.acacia_save_list_slots(
            IntPtr.Zero,
            0,
            (nint)(&required)
        );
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
                    (nint)(&required)
                );
            }
            ThrowIfFailed(status, "Failed to list save slots");

            if (required <= capacity)
                break;
        }

        if (required < bytes.Length)
            Array.Resize(ref bytes, checked((int)required));

        return bytes;
    }

    private static unsafe NativeSaveOperation StartWriteNativeOperation(
        int slotIndex,
        byte[] encoded,
        SaveMetadata? metadata
    )
    {
        using var nativeMetadata = new NativeMetadata(metadata?.ToNativeDictionary());

        fixed (byte* dataPtr = encoded)
        {
            ulong handle = global::Acacia.Engine.NativeMethods.acacia_save_write_async(
                (uint)slotIndex,
                encoded.Length == 0 ? IntPtr.Zero : (IntPtr)dataPtr,
                (uint)encoded.Length,
                nativeMetadata.Keys,
                nativeMetadata.Values,
                nativeMetadata.Count
            );
            return NativeSaveOperation.Track(handle, "Failed to start async save slot write");
        }
    }

    private static NativeSaveOperation StartReadNativeOperation(int slotIndex)
    {
        ulong handle = global::Acacia.Engine.NativeMethods.acacia_save_read_async((uint)slotIndex);
        return NativeSaveOperation.Track(handle, "Failed to start async save slot read");
    }

    private static NativeSaveOperation StartListNativeOperation()
    {
        ulong handle = global::Acacia.Engine.NativeMethods.acacia_save_list_slots_async();
        return NativeSaveOperation.Track(handle, "Failed to start async save slot listing");
    }

    private static NativeSaveOperation StartExistsNativeOperation(int slotIndex)
    {
        ulong handle = global::Acacia.Engine.NativeMethods.acacia_save_exists_async((uint)slotIndex);
        return NativeSaveOperation.Track(handle, "Failed to start async save slot existence check");
    }

    private static NativeSaveOperation StartDeleteNativeOperation(int slotIndex)
    {
        ulong handle = global::Acacia.Engine.NativeMethods.acacia_save_delete_slot_async((uint)slotIndex);
        return NativeSaveOperation.Track(handle, "Failed to start async save slot deletion");
    }

    internal static void RequireSaveSchema(long storedSchemaVersion)
    {
        if (storedSchemaVersion != SaveSchema)
            throw new InvalidOperationException(
                $"Save data: unsupported version {storedSchemaVersion}; expected {SaveSchema}."
            );
    }

    private static NativeSaveSlotInfo[] DecodeNativeSlotInfos(byte[] bytes)
    {
        return JsonSerializer.Deserialize<NativeSaveSlotInfo[]>(bytes) ?? Array.Empty<NativeSaveSlotInfo>();
    }

    internal const int SaveSchema = 0;

    private interface IAutoSaveRunner
    {
        int SlotIndex { get; }
        float IntervalSeconds { get; }
        NativeSaveOperation StartWrite();
    }

    private sealed class AutoSaveRunner<T> : IAutoSaveRunner
        where T : class, new()
    {
        private readonly AutoSaveConfig<T> _config;

        public AutoSaveRunner(AutoSaveConfig<T> config)
        {
            _config = config;
        }

        public int SlotIndex => _config.SlotIndex;
        public float IntervalSeconds => _config.IntervalSeconds;

        public NativeSaveOperation StartWrite()
        {
            T data = _config.DataFactory();
            ArgumentNullException.ThrowIfNull(data);
            SaveMetadata? metadata = _config.MetadataFactory?.Invoke();
            return StartWriteNativeOperation(_config.SlotIndex, Encode(data), metadata);
        }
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
            RequireSaveSchema(SchemaVersion);
            if (
                PlaytimeSeconds.HasValue
                && (
                    !double.IsFinite(PlaytimeSeconds.Value)
                    || PlaytimeSeconds.Value < 0.0
                    || PlaytimeSeconds.Value > float.MaxValue
                )
            )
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
            var timestamp = DateTimeOffset.FromUnixTimeSeconds(TimestampUnixSeconds).UtcDateTime;
            return new SaveSlotInfo(
                checked((int)SlotIndex),
                timestamp,
                checked((int)SchemaVersion),
                PlaytimeSeconds.HasValue ? (float)PlaytimeSeconds.Value : null,
                ThumbnailPath,
                metadata
            );
        }
    }

    internal static bool ReadNativeBoolByte(byte value, string name)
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
        return ex
            is InvalidOperationException
                or IOException
                or InvalidDataException
                or JsonException
                or NotSupportedException
                or UnauthorizedAccessException;
    }
}
