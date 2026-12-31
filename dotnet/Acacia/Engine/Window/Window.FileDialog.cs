#nullable enable
using System.Buffers.Binary;
using System.Runtime.ExceptionServices;

namespace Acacia.Engine.Window;

public sealed partial class Window
{
    /// <summary>
    /// Open a native file-selection dialog parented to this window.
    /// Returns the chosen UTF-8 file paths, or <see langword="null"/> when the user dismisses the dialog.
    /// </summary>
    /// <remarks>
    /// Each filter extension in <see cref="FileDialogOptions.Filters"/> must be given without its leading dot
    /// (for example <c>"png"</c>); <c>"*"</c> alone matches every file. Only one file dialog (open, save, or UI
    /// file input) may be open per window at a time. Throws <see cref="PlatformNotSupportedException"/> on
    /// platforms or hosts without native file dialogs. The await throws if the window closes while the dialog is
    /// open or a selected path is not valid Unicode.
    /// </remarks>
    public AcaciaAwaitable<IReadOnlyList<string>?> OpenFileDialogAsync(
        FileDialogOptions? options = null,
        CancellationToken cancellationToken = default
    )
    {
        cancellationToken.ThrowIfCancellationRequested();
        ulong handle = BeginFileDialog(isSave: false, options, "failed to open file dialog");
        return new AcaciaAwaitable<IReadOnlyList<string>?>(
            FileDialogOperation.TrackOpen(handle, "failed to open file dialog", cancellationToken)
        );
    }

    /// <summary>
    /// Open a native save-file dialog parented to this window.
    /// Returns the chosen UTF-8 file path, or <see langword="null"/> when the user dismisses the dialog.
    /// </summary>
    /// <remarks>
    /// Each filter extension in <see cref="FileDialogOptions.Filters"/> must be given without its leading dot
    /// (for example <c>"sav"</c>); <c>"*"</c> alone matches every file. Only one file dialog (open, save, or UI
    /// file input) may be open per window at a time. Throws <see cref="PlatformNotSupportedException"/> on
    /// platforms or hosts without native file dialogs. The await throws if the window closes while the dialog is
    /// open or the selected path is not valid Unicode.
    /// </remarks>
    public AcaciaAwaitable<string?> SaveFileDialogAsync(
        FileDialogOptions? options = null,
        CancellationToken cancellationToken = default
    )
    {
        cancellationToken.ThrowIfCancellationRequested();
        ulong handle = BeginFileDialog(isSave: true, options, "failed to open save file dialog");
        return new AcaciaAwaitable<string?>(
            FileDialogOperation.TrackSave(handle, "failed to open save file dialog", cancellationToken)
        );
    }

    private unsafe ulong BeginFileDialog(bool isSave, FileDialogOptions? options, string failure)
    {
        byte[] encoded = EncodeFileDialogOptions(options);
        ulong handle = 0;
        StatusCode status;
        fixed (byte* ptr = encoded)
        {
            IntPtr optionsPtr = encoded.Length == 0 ? IntPtr.Zero : (IntPtr)ptr;
            status = isSave
                ? NativeMethods.acacia_window_save_file_dialog_async_by_id(
                    Id.Value,
                    optionsPtr,
                    encoded.Length,
                    (IntPtr)(&handle)
                )
                : NativeMethods.acacia_window_open_file_dialog_async_by_id(
                    Id.Value,
                    optionsPtr,
                    encoded.Length,
                    (IntPtr)(&handle)
                );
        }
        NativeErrors.ThrowIfFailed(status, failure);
        if (handle == 0)
            throw new InvalidOperationException(NativeErrors.Describe(failure));
        return handle;
    }

    private static byte[] EncodeFileDialogOptions(FileDialogOptions? options)
    {
        if (options is null)
            return [];

        using var buffer = new MemoryStream();
        buffer.WriteByte(options.AllowMultiple ? (byte)1 : (byte)0);
        WriteOptionalUtf8(buffer, options.Title, nameof(options.Title));
        WriteOptionalUtf8(buffer, options.Directory, nameof(options.Directory));
        WriteOptionalUtf8(buffer, options.DefaultName, nameof(options.DefaultName));

        IReadOnlyList<FileDialogFilter> filters = options.Filters ?? [];
        WriteUInt32(buffer, checked((uint)filters.Count));
        for (int i = 0; i < filters.Count; i++)
        {
            FileDialogFilter filter = filters[i] ?? throw new ArgumentNullException(nameof(options.Filters));
            WriteUtf8(buffer, filter.Name ?? string.Empty, nameof(filter.Name));
            IReadOnlyList<string> extensions = filter.Extensions ?? [];
            WriteUInt32(buffer, checked((uint)extensions.Count));
            for (int j = 0; j < extensions.Count; j++)
            {
                string ext = extensions[j] ?? throw new ArgumentNullException(nameof(filter.Extensions));
                WriteUtf8(buffer, ext, nameof(filter.Extensions));
            }
        }
        return buffer.ToArray();
    }

    private static void WriteUInt32(MemoryStream buffer, uint value)
    {
        Span<byte> bytes = stackalloc byte[4];
        BinaryPrimitives.WriteUInt32LittleEndian(bytes, value);
        buffer.Write(bytes);
    }

    private static void WriteUtf8(MemoryStream buffer, string value, string paramName)
    {
        ArgumentNullException.ThrowIfNull(value, paramName);
        byte[] bytes = RuntimeReferenceGuards.StrictUtf8.GetBytes(value);
        WriteUInt32(buffer, checked((uint)bytes.Length));
        buffer.Write(bytes);
    }

    private static void WriteOptionalUtf8(MemoryStream buffer, string? value, string paramName)
    {
        if (value is null)
        {
            buffer.WriteByte(0);
            return;
        }
        buffer.WriteByte(1);
        WriteUtf8(buffer, value, paramName);
    }

    private static IReadOnlyList<string> DecodeFileDialogPaths(ReadOnlySpan<byte> bytes)
    {
        if (bytes.Length < 4)
            throw new InvalidOperationException("Native window file dialog payload was truncated.");
        uint count = BinaryPrimitives.ReadUInt32LittleEndian(bytes);
        int offset = 4;
        var paths = new string[count];
        for (int i = 0; i < paths.Length; i++)
        {
            if (offset + 4 > bytes.Length)
                throw new InvalidOperationException("Native window file dialog payload was truncated.");
            uint length = BinaryPrimitives.ReadUInt32LittleEndian(bytes.Slice(offset, 4));
            offset += 4;
            int byteLen = checked((int)length);
            if (offset + byteLen > bytes.Length)
                throw new InvalidOperationException("Native window file dialog payload was truncated.");
            paths[i] = RuntimeReferenceGuards.GetUtf8String(bytes.Slice(offset, byteLen));
            offset += byteLen;
        }
        if (offset != bytes.Length)
            throw new InvalidOperationException("Native window file dialog payload had trailing bytes.");
        return paths;
    }

    /// <summary>
    /// Native file dialog operation polled each frame on the script thread.
    /// Finalizer cleanup is thread-safe without a bound world and guards against
    /// exceptions on the CLR finalizer thread.
    /// </summary>
    private sealed class FileDialogOperation : IResultContinuation<IReadOnlyList<string>?>, IResultContinuation<string?>
    {
        private readonly string _failure;
        private readonly PendingContinuation _pending;
        private ulong _handle;
        private IReadOnlyList<string>? _paths;
        private Exception? _error;
        private volatile bool _finished;

        private FileDialogOperation(ulong handle, string failure, CancellationToken cancellationToken)
        {
            _handle = handle;
            _failure = failure;
            _pending = new PendingContinuation(TryFinish, ct: cancellationToken);
        }

        ~FileDialogOperation()
        {
            try
            {
                Release();
            }
            catch { }
        }

        public bool IsCompleted => _finished;

        internal static IResultContinuation<IReadOnlyList<string>?> TrackOpen(
            ulong handle,
            string failure,
            CancellationToken cancellationToken
        ) => Track(handle, failure, cancellationToken);

        internal static IResultContinuation<string?> TrackSave(
            ulong handle,
            string failure,
            CancellationToken cancellationToken
        ) => Track(handle, failure, cancellationToken);

        private static FileDialogOperation Track(ulong handle, string failure, CancellationToken cancellationToken)
        {
            var operation = new FileDialogOperation(handle, failure, cancellationToken);
            ContinuationScheduler.Add(operation._pending);
            return operation;
        }

        public void Register(Action continuation) => _pending.Register(continuation);

        IReadOnlyList<string>? IResultContinuation<IReadOnlyList<string>?>.GetResult() => TakePathsResult();

        string? IResultContinuation<string?>.GetResult()
        {
            IReadOnlyList<string>? paths = TakePathsResult();
            return paths is { Count: > 0 } ? paths[0] : null;
        }

        private IReadOnlyList<string>? TakePathsResult()
        {
            if (!_finished)
                throw new InvalidOperationException("The window file dialog operation has not finished.");
            if (_error is not null)
                ExceptionDispatchInfo.Throw(_error);
            return _paths;
        }

        private bool TryFinish()
        {
            if (_finished)
                return true;
            ulong handle = Volatile.Read(ref _handle);
            if (handle == 0)
            {
                _finished = true;
                GC.SuppressFinalize(this);
                return true;
            }
            if (NativeMethods.acacia_window_file_dialog_async_is_complete(handle) == 0)
                return false;

            try
            {
                _paths = TakePaths(handle);
            }
            catch (Exception ex)
            {
                _error = ex;
            }
            _finished = true;
            Release();
            GC.SuppressFinalize(this);
            return true;
        }

        private unsafe IReadOnlyList<string>? TakePaths(ulong handle)
        {
            uint required = 0;
            StatusCode status = NativeMethods.acacia_window_file_dialog_async_take(
                handle,
                IntPtr.Zero,
                0,
                (IntPtr)(&required)
            );
            if (status != StatusCode.Ok || required == 0)
                Interlocked.Exchange(ref _handle, 0);
            NativeErrors.ThrowIfFailed(status, _failure);
            if (required == 0)
                return null;

            byte[] bytes = new byte[required];
            uint written = 0;
            fixed (byte* ptr = bytes)
            {
                status = NativeMethods.acacia_window_file_dialog_async_take(
                    handle,
                    (IntPtr)ptr,
                    required,
                    (IntPtr)(&written)
                );
            }
            if (status != StatusCode.Ok || written == required)
                Interlocked.Exchange(ref _handle, 0);
            NativeErrors.ThrowIfFailed(status, _failure);
            if (written != required)
                throw new InvalidOperationException("Native window file dialog buffer contract was violated.");
            return DecodeFileDialogPaths(bytes);
        }

        private void Release()
        {
            ulong handle = Interlocked.Exchange(ref _handle, 0);
            if (handle != 0)
                _ = NativeMethods.acacia_window_file_dialog_async_dispose(handle);
        }
    }
}
