using Acacia.Engine.Input;

namespace Acacia.Engine;

/// <summary>
/// The input state owned by the running scripts: the handler table of every
/// input event, the native contexts pushed through
/// <see cref="InputUser.PushContext"/> and the text sessions begun through
/// <see cref="Input.BeginTextInput"/>. Those native objects are tagged with
/// the session generation, so ending the session ends every one of them,
/// whatever happened to the managed handles.
/// </summary>
internal sealed partial class InputSession
{
    private bool _pushedContexts;
    private bool _beganText;

    private InputSession(ulong generation) => Generation = generation;

    /// <summary>The session the running scripts use.</summary>
    internal static InputSession Current { get; private set; } = new(1);

    /// <summary>Tags every context and text session this session opens; never zero.</summary>
    internal ulong Generation { get; }

    /// <summary>Whether <see cref="End"/> already ended this session.</summary>
    internal bool HasEnded { get; private set; }

    /// <summary>The handlers of every input event this session's scripts subscribed.</summary>
    internal InputHandlerTable Handlers { get; } = new();

    internal InputContext PushContext(int userIndex, InputActionMap map, int priority, InputBlocking blocking)
    {
        // The native context's name is only for diagnostics; the map names it.
        byte[] mapBytes = RuntimeReferenceGuards.StrictUtf8.GetBytes(map.Name);

        unsafe
        {
            fixed (byte* mapPtr = mapBytes)
            {
                uint id = NativeMethods.acacia_input_push_context(
                    userIndex,
                    (IntPtr)mapPtr,
                    mapBytes.Length,
                    priority,
                    (IntPtr)mapPtr,
                    mapBytes.Length,
                    (byte)blocking,
                    Generation
                );
                if (id == uint.MaxValue)
                    throw new InvalidOperationException(NativeErrors.Describe("Input context push failed"));
                _pushedContexts = true;
                return new InputContext(this, userIndex, id, map);
            }
        }
    }

    internal TextInputSession BeginText(in TextInputOptions options)
    {
        EnumGuards.ThrowIfUndefined(options.Purpose, nameof(options));
        Mathematics.Rect area = options.CandidateArea;
        bool hasArea = area != default;
        ulong handle = NativeMethods.acacia_input_text_session_begin(
            Generation,
            area.X,
            area.Y,
            area.Width,
            area.Height,
            hasArea ? (byte)1 : (byte)0,
            options.BlockGameplayKeys ? (byte)1 : (byte)0,
            options.Purpose
        );
        if (handle == 0)
            throw new InvalidOperationException(NativeErrors.Describe("Text input session begin failed"));
        _beganText = true;
        return new TextInputSession(this, handle);
    }

    /// <summary>
    /// Ends the current session: drops its handlers, pops the contexts its
    /// scripts pushed, ends the text sessions they began and begins the next
    /// session. Runs at play exit and on every gameplay assembly reload.
    /// </summary>
    internal static void End()
    {
        InputSession ended = Current;
        Current = new InputSession(ended.Generation + 1);
        ended.HasEnded = true;
        ended.Handlers.Clear();
        ended.CancelRebinds();
        // Both run whatever the other reports; the first failure is the one thrown.
        string? failure = null;
        try
        {
            InputProviderRuntime.End();
        }
        catch (Exception error)
        {
            failure = error.Message;
        }
        if (ended._beganText && NativeMethods.acacia_input_text_sessions_end(ended.Generation) != StatusCode.Ok)
            failure ??= NativeErrors.Describe("Input session text input end failed");
        if (ended._pushedContexts && NativeMethods.acacia_input_pop_session_contexts(ended.Generation) != StatusCode.Ok)
            failure ??= NativeErrors.Describe("Input session context pop failed");
        if (failure != null)
            throw new InvalidOperationException(failure);
    }

    private readonly List<InputRebindOperation> _rebinds = new();

    internal unsafe InputRebind StartRebind(InputBindingSlot slot, in InputRebindOptions options)
    {
        if (options.Timeout < TimeSpan.Zero)
            throw new ArgumentOutOfRangeException(nameof(options));
        EnumGuards.ThrowIfUndefined(options.Conflicts, nameof(options));
        InputBindingKey key = slot.Key;
        ulong handle = NativeMethods.acacia_input_rebind_start(
            (IntPtr)(&key),
            options.CancelWith.Id,
            options.Timeout.TotalSeconds,
            (byte)options.Conflicts
        );
        if (handle == 0)
            throw new InvalidOperationException(NativeErrors.Describe("Input rebind start failed"));
        var operation = new InputRebindOperation(this, slot, handle);
        _rebinds.Add(operation);
        return new(operation);
    }

    private void CancelRebinds()
    {
        foreach (var operation in _rebinds)
            operation.Cancel();
        _rebinds.Clear();
    }

    internal List<InputRebindOperation>? TakeFinishedRebinds()
    {
        List<InputRebindOperation>? finished = null;
        for (int i = 0; i < _rebinds.Count; )
        {
            var operation = _rebinds[i];
            operation.Refresh();
            if (operation.Status == InputRebindStatus.Listening)
            {
                i++;
                continue;
            }
            (finished ??= new()).Add(operation);
            _rebinds.RemoveAt(i);
        }
        return finished;
    }
}
