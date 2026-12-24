using System.Runtime.ExceptionServices;

namespace Acacia.Engine.Window;

public sealed partial class Window
{
    /// <summary>
    /// Read the window's clipboard as text. The platform is asked after the frame and the await
    /// finishes on a later one with the text, which is empty when the clipboard holds none.
    /// Throws at once when the window has closed or no window backend serves the game. The await
    /// throws when the platform refuses, has no clipboard for the window or never answers, when
    /// the window loses focus before the answer, and when it closes before it. A cancelled token
    /// stops the awaiting code from resuming.
    /// </summary>
    public AcaciaAwaitable<string> ReadClipboardTextAsync(CancellationToken cancellationToken = default)
    {
        cancellationToken.ThrowIfCancellationRequested();
        ulong handle = NativeMethods.acacia_window_read_clipboard_text_async_by_id(Id.Value);
        return new AcaciaAwaitable<string>(
            ClipboardOperation.Track(handle, "failed to read window clipboard text", cancellationToken)
        );
    }

    /// <summary>
    /// Put <paramref name="text"/> on the window's clipboard. The platform is handed the text
    /// after the frame and the await finishes on a later one, once the platform has taken it.
    /// It throws as <see cref="ReadClipboardTextAsync"/> does. A cancelled token stops the
    /// awaiting code from resuming and leaves the write running.
    /// </summary>
    public unsafe AcaciaAwaitable WriteClipboardTextAsync(string text, CancellationToken cancellationToken = default)
    {
        ArgumentNullException.ThrowIfNull(text);
        byte[] bytes = RuntimeReferenceGuards.StrictUtf8.GetBytes(text);
        cancellationToken.ThrowIfCancellationRequested();
        ulong handle;
        fixed (byte* ptr = bytes)
        {
            handle = NativeMethods.acacia_window_write_clipboard_text_async_by_id(Id.Value, (IntPtr)ptr, bytes.Length);
        }
        return new AcaciaAwaitable(
            ClipboardOperation.Track(handle, "failed to write window clipboard text", cancellationToken)
        );
    }

    /// <summary>
    /// A clipboard read or write the window system runs behind a native handle. The script
    /// thread polls it in each frame's <see cref="ContinuationScheduler.Tick"/>, and in the
    /// frame the exchange ends it takes the result and resumes the code awaiting it, which may
    /// have begun to wait on any thread. Taking the result releases the handle; the finalizer
    /// releases one nothing waits on any more, as after a cancelled await.
    /// </summary>
    private sealed class ClipboardOperation : IResultContinuation<string>, IExceptionContinuation
    {
        private readonly string _failure;
        private readonly PendingContinuation _pending;
        private ulong _handle;
        private string _text = string.Empty;
        private Exception? _error;
        private volatile bool _finished;

        private ClipboardOperation(ulong handle, string failure, CancellationToken cancellationToken)
        {
            _handle = handle;
            _failure = failure;
            _pending = new PendingContinuation(TryFinish, ct: cancellationToken);
        }

        ~ClipboardOperation()
        {
            Release();
        }

        public bool IsCompleted => _finished;

        /// <summary>
        /// Wait on the exchange a native call began behind <paramref name="handle"/>. A zero
        /// handle means it did not begin, and throws with <paramref name="failure"/> and the
        /// native error.
        /// </summary>
        internal static ClipboardOperation Track(ulong handle, string failure, CancellationToken cancellationToken)
        {
            if (handle == 0)
                throw new InvalidOperationException(NativeErrors.Describe(failure));
            var operation = new ClipboardOperation(handle, failure, cancellationToken);
            ContinuationScheduler.Add(operation._pending);
            return operation;
        }

        public void Register(Action continuation) => _pending.Register(continuation);

        string IResultContinuation<string>.GetResult() => Result();

        void IExceptionContinuation.GetResult() => _ = Result();

        private string Result()
        {
            if (!_finished)
                throw new InvalidOperationException("The window clipboard operation has not finished.");
            if (_error is not null)
                ExceptionDispatchInfo.Throw(_error);
            return _text;
        }

        /// <summary>Take the result once the exchange has ended. Returns whether it has.</summary>
        private bool TryFinish()
        {
            if (_finished)
                return true;
            if (NativeMethods.acacia_window_clipboard_async_is_complete(_handle) == 0)
                return false;

            try
            {
                _text = TakeText();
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

        /// <summary>
        /// Take the exchange's text, empty for a write. A take that returns the text or fails
        /// releases the native handle, and so clears <see cref="_handle"/>.
        /// </summary>
        private unsafe string TakeText()
        {
            uint required = 0;
            StatusCode status = NativeMethods.acacia_window_clipboard_async_take(
                _handle,
                IntPtr.Zero,
                0,
                (IntPtr)(&required)
            );
            if (status != StatusCode.Ok || required == 0)
                _handle = 0;
            NativeErrors.ThrowIfFailed(status, _failure);
            if (required == 0)
                return string.Empty;

            byte[] bytes = new byte[required];
            uint written = 0;
            fixed (byte* ptr = bytes)
            {
                status = NativeMethods.acacia_window_clipboard_async_take(
                    _handle,
                    (IntPtr)ptr,
                    required,
                    (IntPtr)(&written)
                );
            }
            if (status != StatusCode.Ok || written == required)
                _handle = 0;
            NativeErrors.ThrowIfFailed(status, _failure);
            if (written != required)
                throw new InvalidOperationException("Native window clipboard buffer contract was violated.");
            return RuntimeReferenceGuards.GetUtf8String(bytes);
        }

        /// <summary>Release the native handle when no take has.</summary>
        private void Release()
        {
            ulong handle = Interlocked.Exchange(ref _handle, 0);
            if (handle != 0)
                _ = NativeMethods.acacia_window_clipboard_async_dispose(handle);
        }
    }
}
