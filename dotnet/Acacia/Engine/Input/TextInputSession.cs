using Acacia.Engine.Mathematics;

namespace Acacia.Engine.Input;

/// <summary>
/// A script's claim on text input, from <see cref="Input.BeginTextInput"/>.
/// The main window takes text while any session is open or a UI field has
/// focus, so a field losing focus does not end the session's text. Ending the
/// running scripts' session, at play exit or reload, ends every text session
/// they began.
/// </summary>
public sealed class TextInputSession : IDisposable
{
    private readonly InputSession _owner;
    private ulong _handle;

    internal TextInputSession(InputSession owner, ulong handle)
    {
        _owner = owner;
        _handle = handle;
    }

    /// <summary>Whether the session still claims text input.</summary>
    public bool IsActive => _handle != 0 && !_owner.HasEnded;

    /// <summary>Whether the input method holds text it has not committed yet.</summary>
    public bool IsComposing => Composition.Length > 0;

    /// <summary>The text the input method is composing (its preedit), not yet committed.</summary>
    public string Composition => IsActive ? ReadComposition(out _, out _) : string.Empty;

    /// <summary>
    /// The part of <see cref="Composition"/> the input method selected, in
    /// UTF-16 indices; an empty range at its end when it selected nothing.
    /// </summary>
    public Range CompositionSelection
    {
        get
        {
            if (!IsActive)
                return new Range(0, 0);
            string text = ReadComposition(out byte[] bytes, out (int Start, int End)? selection);
            if (selection is not { } bytesSelected)
                return new Range(text.Length, text.Length);
            int start = RuntimeReferenceGuards.StrictUtf8.GetCharCount(
                bytes,
                0,
                Math.Clamp(bytesSelected.Start, 0, bytes.Length)
            );
            int end = RuntimeReferenceGuards.StrictUtf8.GetCharCount(
                bytes,
                0,
                Math.Clamp(bytesSelected.End, 0, bytes.Length)
            );
            return new Range(start, Math.Max(start, end));
        }
    }

    /// <summary>The text committed this frame, in the order it arrived.</summary>
    public string CommittedThisFrame => IsActive ? ReadCommitted() : string.Empty;

    /// <summary>
    /// Whether the player submitted the text this frame: pressed Enter, or a
    /// phone keyboard's return key, outside a composition, or Done on the
    /// engine's on-screen keyboard, whose text is committed in the same frame.
    /// The session stays open until it is disposed.
    /// </summary>
    public bool SubmittedThisFrame => IsActive && ReadFlag(NativeMethods.acacia_input_text_submitted());

    /// <summary>
    /// Whether the player cancelled the text this frame: pressed Escape outside
    /// a composition, or Cancel on the engine's on-screen keyboard, which
    /// commits nothing. The session stays open until it is disposed.
    /// </summary>
    public bool CancelledThisFrame => IsActive && ReadFlag(NativeMethods.acacia_input_text_cancelled());

    /// <summary>
    /// Moves where the input method composes, in the main window's physical
    /// pixels; the default rectangle lets the platform place its candidates.
    /// </summary>
    public void SetCandidateArea(Rect area)
    {
        if (!IsActive)
            throw new InvalidOperationException("The text input session has ended.");
        bool hasArea = area != default;
        StatusCode status = NativeMethods.acacia_input_text_session_set_candidate_area(
            _handle,
            area.X,
            area.Y,
            area.Width,
            area.Height,
            hasArea ? (byte)1 : (byte)0
        );
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(
                NativeErrors.Describe("Text input candidate area update failed", status)
            );
    }

    /// <summary>Ends this session's claim on text input. Ending an ended session does nothing.</summary>
    public void Dispose()
    {
        if (IsActive)
            _ = NativeMethods.acacia_input_text_session_end(_handle);
        _handle = 0;
    }

    private static bool ReadFlag(byte value)
    {
        InputGuards.RequireBoolByte(value, nameof(value));
        return value != 0;
    }

    private static unsafe string ReadComposition(out byte[] bytes, out (int Start, int End)? selection)
    {
        int* range = stackalloc int[2];
        int required = NativeMethods.acacia_input_text_composition(IntPtr.Zero, 0, (IntPtr)range);
        selection = range[0] < 0 ? null : (range[0], range[1]);
        if (required <= 0)
        {
            bytes = Array.Empty<byte>();
            return string.Empty;
        }

        bytes = new byte[required];
        fixed (byte* ptr = bytes)
        {
            int written = NativeMethods.acacia_input_text_composition((IntPtr)ptr, bytes.Length, IntPtr.Zero);
            if (written != bytes.Length)
                throw new InvalidOperationException("The text input composition changed while it was read.");
        }
        return RuntimeReferenceGuards.StrictUtf8.GetString(bytes);
    }

    private static unsafe string ReadCommitted()
    {
        int required = NativeMethods.acacia_input_keyboard_text(IntPtr.Zero, 0);
        if (required <= 0)
            return string.Empty;

        byte[] buffer = new byte[required];
        fixed (byte* ptr = buffer)
        {
            int written = NativeMethods.acacia_input_keyboard_text((IntPtr)ptr, buffer.Length);
            int byteCount = Math.Min(buffer.Length, Math.Max(0, written));
            return RuntimeReferenceGuards.StrictUtf8.GetString(buffer, 0, byteCount);
        }
    }
}
