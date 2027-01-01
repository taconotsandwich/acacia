using System.Runtime.InteropServices;
using System.Text;
using Acacia.Engine.CompilerServices;
using Acacia.Engine.Serialization;

namespace Acacia.Engine.Persistence;

public static partial class SaveSystem
{
    private static readonly object AutoSaveGate = new();
    private static IAutoSaveRunner? _autoSaveRunner;
    private static float _autoSaveElapsed;
    private static NativeSaveOperation? _autoSaveWrite;
    private static IAutoSaveRunner? _autoSaveWriter;

    public static void Register<T>()
        where T : class, new()
    {
        _ = PersistenceRegistry.GetSave<T>();
    }

    // A slot is named with 1 to 64 lowercase ASCII letters, digits, '-' and '_'; the store refuses
    // any other name. A save records the data version of its type: its [Version], or 0.

    public static void Write<T>(string slot, T data, SaveMetadata? metadata = null)
        where T : class, new()
    {
        ArgumentNullException.ThrowIfNull(data);
        byte[] name = SlotBytes(slot);
        WriteEncoded(name, Encode(data, out int dataVersion), dataVersion, metadata);
    }

    /// <summary>Read the save in <paramref name="slot"/>, or null when the slot is empty.</summary>
    public static SaveReadResult<T>? Read<T>(string slot)
        where T : class, new()
    {
        byte[] name = SlotBytes(slot);
        _ = PersistenceRegistry.GetSave<T>();
        return ToReadResult<T>(ReadNative(name));
    }

    public static T ReadOrDefault<T>(string slot)
        where T : class, new()
    {
        return DataOrDefault(Read<T>(slot));
    }

    public static IReadOnlyList<SaveSlotInfo> ListSlots()
    {
        return ToSlotInfos(ListSlotsNative());
    }

    public static unsafe bool Exists(string slot)
    {
        byte[] name = SlotBytes(slot);

        byte exists = 0;
        StatusCode status;
        fixed (byte* namePtr = name)
            status = global::Acacia.Engine.NativeMethods.acacia_save_exists(
                (IntPtr)namePtr,
                (uint)name.Length,
                (nint)(&exists)
            );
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
        catch (InvalidOperationException ex)
        {
            return SaveStorageStatus.Unavailable(ex.Message);
        }
    }

    public static unsafe void DeleteSlot(string slot)
    {
        byte[] name = SlotBytes(slot);

        StatusCode status;
        fixed (byte* namePtr = name)
            status = global::Acacia.Engine.NativeMethods.acacia_save_delete_slot((IntPtr)namePtr, (uint)name.Length);
        ThrowIfFailed(status, "Failed to delete save slot");
    }

    // The async members run on the store's worker in the order they start, after every earlier
    // async operation on the same slot, from C# or Rust. Each awaitable finishes on the script
    // thread in the frame its operation does, whichever thread awaits it; a call that cannot
    // start throws here, and one that fails throws from the await. A cancelled token stops the
    // awaiting code from resuming and leaves the operation running.

    public static AcaciaAwaitable WriteAsync<T>(
        string slot,
        T data,
        SaveMetadata? metadata = null,
        CancellationToken cancellationToken = default
    )
        where T : class, new()
    {
        ArgumentNullException.ThrowIfNull(data);
        byte[] name = SlotBytes(slot);
        cancellationToken.ThrowIfCancellationRequested();
        byte[] encoded = Encode(data, out int dataVersion);
        return StartWriteNativeOperation(name, encoded, dataVersion, metadata).Awaitable(cancellationToken);
    }

    /// <summary>Read the save in <paramref name="slot"/>, or null when the slot is empty.</summary>
    public static AcaciaAwaitable<SaveReadResult<T>?> ReadAsync<T>(
        string slot,
        CancellationToken cancellationToken = default
    )
        where T : class, new()
    {
        byte[] name = SlotBytes(slot);
        cancellationToken.ThrowIfCancellationRequested();
        _ = PersistenceRegistry.GetSave<T>();
        return StartReadNativeOperation(name).Awaitable(ToReadResult<T>, cancellationToken);
    }

    public static AcaciaAwaitable<T> ReadOrDefaultAsync<T>(string slot, CancellationToken cancellationToken = default)
        where T : class, new()
    {
        byte[] name = SlotBytes(slot);
        cancellationToken.ThrowIfCancellationRequested();
        _ = PersistenceRegistry.GetSave<T>();
        return StartReadNativeOperation(name)
            .Awaitable(static read => DataOrDefault(ToReadResult<T>(read)), cancellationToken);
    }

    public static AcaciaAwaitable<IReadOnlyList<SaveSlotInfo>> ListSlotsAsync(
        CancellationToken cancellationToken = default
    )
    {
        return ListSlotsAsync(static slots => slots, cancellationToken);
    }

    public static AcaciaAwaitable<bool> ExistsAsync(string slot, CancellationToken cancellationToken = default)
    {
        byte[] name = SlotBytes(slot);
        cancellationToken.ThrowIfCancellationRequested();
        return StartExistsNativeOperation(name).Awaitable(static result => result.BoolValue, cancellationToken);
    }

    public static AcaciaAwaitable DeleteSlotAsync(string slot, CancellationToken cancellationToken = default)
    {
        byte[] name = SlotBytes(slot);
        cancellationToken.ThrowIfCancellationRequested();
        return StartDeleteNativeOperation(name).Awaitable(cancellationToken);
    }

    public static void ConfigureAutoSave<T>(AutoSaveConfig<T>? config)
        where T : class, new()
    {
        if (config is not null)
        {
            ArgumentNullException.ThrowIfNull(config.Slot);
            RequireSlotName(config.Slot);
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
    // count toward the next one. A finished write is reported to the runner that started it while
    // that runner is still the configured one, before the next write starts.
    internal static void TickAutoSave(float deltaSeconds)
    {
        RuntimeReferenceGuards.RequireNonNegative(deltaSeconds, nameof(deltaSeconds));

        NativeSaveOperation? ended;
        IAutoSaveRunner? endedBy;
        lock (AutoSaveGate)
        {
            if (_autoSaveWrite is { IsCompleted: false })
                return;
            ended = _autoSaveWrite;
            endedBy = _autoSaveWriter;
            _autoSaveWrite = null;
            _autoSaveWriter = null;
            if (!ReferenceEquals(endedBy, _autoSaveRunner))
                ended = null;
        }

        if (ended is not null)
            endedBy!.Report(ended.Error);

        IAutoSaveRunner runner;
        lock (AutoSaveGate)
        {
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
        {
            _autoSaveWrite = write;
            _autoSaveWriter = runner;
        }
    }

    internal static void ResetForPlayExit()
    {
        lock (AutoSaveGate)
        {
            _autoSaveRunner = null;
            _autoSaveElapsed = 0f;
            _autoSaveWrite = null;
            _autoSaveWriter = null;
        }

        NativeSaveOperation.ForgetAll();
    }

    /// <summary>
    /// The tree bytes of <paramref name="data"/>, and the data version its type writes: the
    /// <c>$version</c> of its table, or the default version when it stores none.
    /// </summary>
    internal static byte[] Encode<T>(T data, out int dataVersion)
        where T : class, new()
    {
        _ = PersistenceRegistry.GetSave<T>();
        Dictionary<string, object> table;
        try
        {
            table = TreeSerializer.WriteTable(data);
        }
        catch (TreeValueException error)
        {
            throw PersistenceException.Serialization(error);
        }
        dataVersion = table.TryGetValue(TreeWriter.VersionKey, out object? version)
            ? checked((int)(long)version)
            : TreeReader.DefaultVersion;
        return BinaryValueWriter.EncodeTable(table);
    }

    // Strict: a stored key the type no longer has, a value of the wrong type or an unknown enum
    // name throws a PersistenceException naming its path. A missing key keeps the initializer.
    internal static T Decode<T>(ReadOnlySpan<byte> bytes)
        where T : class, new()
    {
        _ = PersistenceRegistry.GetSave<T>();
        try
        {
            return TreeSerializer.Read<T>(bytes, TreeLoadMode.Strict);
        }
        catch (TreeValueException error)
        {
            throw PersistenceException.Serialization(error);
        }
    }

    /// <summary>
    /// Refuse a <paramref name="slot"/> the store would refuse, for a configuration that reaches the
    /// store only when its first save is due.
    /// </summary>
    private static void RequireSlotName(string slot)
    {
        bool valid = slot.Length is >= 1 and <= 64;
        foreach (char letter in slot)
            valid &= char.IsAsciiLetterLower(letter) || char.IsAsciiDigit(letter) || letter is '-' or '_';
        if (!valid)
            throw new PersistenceException(
                PersistenceError.InvalidSlotName,
                $"invalid save slot name '{slot}': a slot name is 1 to 64 characters of lowercase ASCII letters, "
                    + "digits, '-' and '_'"
            );
    }

    /// <summary>The UTF-8 bytes of <paramref name="slot"/>, as the store takes a slot name.</summary>
    private static byte[] SlotBytes(string slot)
    {
        ArgumentNullException.ThrowIfNull(slot);
        return Encoding.UTF8.GetBytes(slot);
    }

    private static SaveReadResult<T>? ToReadResult<T>(NativeSaveResult read)
        where T : class, new()
    {
        return read.Exists ? new SaveReadResult<T>(Decode<T>(read.Bytes), read.DataVersion) : null;
    }

    private static T DataOrDefault<T>(SaveReadResult<T>? result)
        where T : class, new()
    {
        return result?.Data ?? new T();
    }

    /// <summary>
    /// The slots in the native list: a count, then for each slot its name, data version,
    /// timestamp, play time, metadata pairs and thumbnail, little-endian.
    /// </summary>
    private static IReadOnlyList<SaveSlotInfo> ToSlotInfos(byte[] bytes)
    {
        if (bytes.Length == 0)
            return Array.Empty<SaveSlotInfo>();

        try
        {
            var reader = new ArenaSpanReader(bytes);
            uint count = reader.ReadU32();
            var slots = new List<SaveSlotInfo>();
            for (uint i = 0; i < count; i++)
                slots.Add(ReadSlotInfo(ref reader));
            if (reader.Remaining != 0)
                throw PersistenceException.InvalidData(
                    $"The save slot list has {reader.Remaining} trailing bytes."
                );
            return slots;
        }
        catch (ArgumentOutOfRangeException ex)
        {
            throw PersistenceException.InvalidData("The save slot list is truncated.", ex);
        }
    }

    private static SaveSlotInfo ReadSlotInfo(ref ArenaSpanReader reader)
    {
        string name = reader.ReadString();
        int dataVersion = reader.ReadI32();
        long timestamp = reader.ReadI64();
        double? playtime = ReadFlag(ref reader, "play time") ? reader.ReadF64() : null;

        uint pairs = reader.ReadU32();
        var metadata = new Dictionary<string, string>(StringComparer.Ordinal);
        for (uint i = 0; i < pairs; i++)
        {
            string key = reader.ReadString();
            RuntimeReferenceGuards.RequireName(key, nameof(key));
            metadata[key] = reader.ReadString();
        }

        SaveThumbnail? thumbnail = null;
        if (ReadFlag(ref reader, "thumbnail"))
        {
            int width = checked((int)reader.ReadU32());
            int height = checked((int)reader.ReadU32());
            byte[] pixels = reader.ReadBytes(checked(width * height * 4)).ToArray();
            thumbnail = new SaveThumbnail(width, height, pixels);
        }

        return new SaveSlotInfo(
            name,
            dataVersion,
            DateTimeOffset.FromUnixTimeSeconds(timestamp).UtcDateTime,
            playtime,
            thumbnail,
            metadata
        );
    }

    private static bool ReadFlag(ref ArenaSpanReader reader, string what)
    {
        byte flag = reader.ReadU8();
        return flag switch
        {
            0 => false,
            1 => true,
            _ => throw PersistenceException.InvalidData($"The save slot {what} flag is {flag}, not 0 or 1."),
        };
    }

    private static unsafe void WriteEncoded(byte[] name, byte[] encoded, int dataVersion, SaveMetadata? metadata)
    {
        using var nativeMetadata = new NativeMetadata(metadata?.ToNativeDictionary());
        SaveThumbnail? thumbnail = metadata?.Thumbnail;
        ReadOnlySpan<byte> pixels = thumbnail is null ? default : thumbnail.PixelSpan;

        fixed (byte* namePtr = name)
        fixed (byte* dataPtr = encoded)
        fixed (byte* pixelsPtr = pixels)
        {
            StatusCode status = global::Acacia.Engine.NativeMethods.acacia_save_write(
                (IntPtr)namePtr,
                (uint)name.Length,
                encoded.Length == 0 ? IntPtr.Zero : (IntPtr)dataPtr,
                (uint)encoded.Length,
                dataVersion,
                nativeMetadata.Keys,
                nativeMetadata.Values,
                nativeMetadata.Count,
                (uint)(thumbnail?.Width ?? 0),
                (uint)(thumbnail?.Height ?? 0),
                (IntPtr)pixelsPtr,
                (uint)pixels.Length
            );
            ThrowIfFailed(status, "Failed to write save slot");
        }
    }

    private static unsafe NativeSaveResult ReadNative(byte[] name)
    {
        fixed (byte* namePtr = name)
            return ReadNative((IntPtr)namePtr, (uint)name.Length);
    }

    private static unsafe NativeSaveResult ReadNative(IntPtr namePtr, uint nameLength)
    {
        uint required = 0;
        int dataVersion = 0;
        StatusCode status = global::Acacia.Engine.NativeMethods.acacia_save_read(
            namePtr,
            nameLength,
            IntPtr.Zero,
            0,
            (nint)(&required),
            (nint)(&dataVersion)
        );

        if (status == StatusCode.ComponentNotFound)
        {
            global::Acacia.Engine.NativeMethods.acacia_error_clear();
            return NativeSaveResult.Missing;
        }
        ThrowIfFailed(status, "Failed to read save slot");

        if (required == 0)
        {
            return new NativeSaveResult(true, Array.Empty<byte>(), dataVersion, false);
        }

        byte[] bytes;
        while (true)
        {
            bytes = new byte[checked((int)required)];
            uint capacity = checked((uint)bytes.Length);
            fixed (byte* ptr = bytes)
            {
                status = global::Acacia.Engine.NativeMethods.acacia_save_read(
                    namePtr,
                    nameLength,
                    (IntPtr)ptr,
                    capacity,
                    (nint)(&required),
                    (nint)(&dataVersion)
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

        return new NativeSaveResult(true, bytes, dataVersion, false);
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
        byte[] name,
        byte[] encoded,
        int dataVersion,
        SaveMetadata? metadata
    )
    {
        using var nativeMetadata = new NativeMetadata(metadata?.ToNativeDictionary());
        SaveThumbnail? thumbnail = metadata?.Thumbnail;
        ReadOnlySpan<byte> pixels = thumbnail is null ? default : thumbnail.PixelSpan;

        fixed (byte* namePtr = name)
        fixed (byte* dataPtr = encoded)
        fixed (byte* pixelsPtr = pixels)
        {
            ulong handle = global::Acacia.Engine.NativeMethods.acacia_save_write_async(
                (IntPtr)namePtr,
                (uint)name.Length,
                encoded.Length == 0 ? IntPtr.Zero : (IntPtr)dataPtr,
                (uint)encoded.Length,
                dataVersion,
                nativeMetadata.Keys,
                nativeMetadata.Values,
                nativeMetadata.Count,
                (uint)(thumbnail?.Width ?? 0),
                (uint)(thumbnail?.Height ?? 0),
                (IntPtr)pixelsPtr,
                (uint)pixels.Length
            );
            return NativeSaveOperation.Track(handle, "Failed to start async save slot write");
        }
    }

    private static unsafe NativeSaveOperation StartReadNativeOperation(byte[] name)
    {
        ulong handle;
        fixed (byte* namePtr = name)
            handle = global::Acacia.Engine.NativeMethods.acacia_save_read_async((IntPtr)namePtr, (uint)name.Length);
        return NativeSaveOperation.Track(handle, "Failed to start async save slot read");
    }

    private static NativeSaveOperation StartListNativeOperation()
    {
        ulong handle = global::Acacia.Engine.NativeMethods.acacia_save_list_slots_async();
        return NativeSaveOperation.Track(handle, "Failed to start async save slot listing");
    }

    private static unsafe NativeSaveOperation StartExistsNativeOperation(byte[] name)
    {
        ulong handle;
        fixed (byte* namePtr = name)
            handle = global::Acacia.Engine.NativeMethods.acacia_save_exists_async((IntPtr)namePtr, (uint)name.Length);
        return NativeSaveOperation.Track(handle, "Failed to start async save slot existence check");
    }

    private static unsafe NativeSaveOperation StartDeleteNativeOperation(byte[] name)
    {
        ulong handle;
        fixed (byte* namePtr = name)
            handle = global::Acacia.Engine.NativeMethods.acacia_save_delete_slot_async(
                (IntPtr)namePtr,
                (uint)name.Length
            );
        return NativeSaveOperation.Track(handle, "Failed to start async save slot deletion");
    }

    private interface IAutoSaveRunner
    {
        float IntervalSeconds { get; }
        NativeSaveOperation StartWrite();
        void Report(Exception? error);
    }

    private sealed class AutoSaveRunner<T> : IAutoSaveRunner
        where T : class, new()
    {
        private readonly AutoSaveConfig<T> _config;
        private readonly byte[] _slot;

        public AutoSaveRunner(AutoSaveConfig<T> config)
        {
            _config = config;
            _slot = SlotBytes(config.Slot);
        }

        public float IntervalSeconds => _config.IntervalSeconds;

        public NativeSaveOperation StartWrite()
        {
            _config.OnStarted?.Invoke();
            try
            {
                T data = _config.DataFactory();
                ArgumentNullException.ThrowIfNull(data);
                SaveMetadata? metadata = _config.MetadataFactory?.Invoke();
                byte[] encoded = Encode(data, out int dataVersion);
                return StartWriteNativeOperation(_slot, encoded, dataVersion, metadata);
            }
            catch (Exception error)
            {
                _config.OnFailed?.Invoke(error);
                throw;
            }
        }

        public void Report(Exception? error)
        {
            if (error is null)
                _config.OnCompleted?.Invoke();
            else
                _config.OnFailed?.Invoke(error);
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

    internal static bool ReadNativeBoolByte(byte value, string name)
    {
        if (value > 1)
            throw new InvalidOperationException($"{name} returned invalid boolean byte {value}.");
        return value != 0;
    }

    private static void ThrowIfFailed(StatusCode status, string message)
    {
        if (status != StatusCode.Ok)
            throw PersistenceException.Failure(message, status);
    }
}
