using System.Text.Json;

namespace Acacia.Engine.Persistence;

public static partial class SaveSystem
{
    private static async ValueTask WriteObjectCoreAsync<T>(
        int slotIndex,
        SaveDescriptor<T> descriptor,
        T data,
        SaveMetadata? metadata,
        CancellationToken cancellationToken)
        where T : class, new()
    {
        byte[] encoded = descriptor.Codec.Encode(data);
        await WriteEncodedCoreAsync(slotIndex, encoded, metadata, cancellationToken)
            .ConfigureAwait(false);
    }

    private static async ValueTask WriteEncodedCoreAsync(
        int slotIndex,
        byte[] encoded,
        SaveMetadata? metadata,
        CancellationToken cancellationToken)
    {
        await StartWriteNativeOperation(slotIndex, encoded, metadata)
            .WaitAsync(cancellationToken)
            .ConfigureAwait(false);
    }

    private static unsafe void WriteEncoded(
        int slotIndex,
        byte[] encoded,
        SaveMetadata? metadata)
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
        byte[] encoded,
        SaveMetadata? metadata,
        Action? onFinished = null)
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

    internal static void RequireSaveSchema(long storedSchemaVersion)
    {
        if (storedSchemaVersion != SaveSchema)
            throw new InvalidOperationException(
                $"Save schema version {storedSchemaVersion} is unsupported; expected {SaveSchema}.");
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
}
