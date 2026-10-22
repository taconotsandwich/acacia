namespace Acacia.Engine;

/// <summary>
/// The input state owned by the running scripts: the handler table of every
/// input event, and the native contexts pushed through
/// <see cref="InputUser.PushContext"/>. Those contexts are tagged with the
/// session generation, so ending the session pops every one of them, whatever
/// happened to the managed handles.
/// </summary>
internal sealed class InputSession
{
    private bool _pushedContexts;

    private InputSession(ulong generation) => Generation = generation;

    /// <summary>The session the running scripts use.</summary>
    internal static InputSession Current { get; private set; } = new(1);

    /// <summary>Tags every context this session pushes; never zero.</summary>
    internal ulong Generation { get; }

    /// <summary>Whether <see cref="End"/> already ended this session.</summary>
    internal bool HasEnded { get; private set; }

    /// <summary>The handlers of every input event this session's scripts subscribed.</summary>
    internal InputHandlerTable Handlers { get; } = new();

    internal InputContext PushContext(int userIndex, InputActionMap map, int priority, InputBlocking blocking)
    {
        // The native context's name is only for diagnostics; the map names it.
        byte[] mapBytes = InputGuards.StrictUtf8.GetBytes(map.Name);

        unsafe
        {
            fixed (byte* mapPtr = mapBytes)
            {
                uint id = NativeMethods.acacia_input_push_context(
                    userIndex, (IntPtr)mapPtr, mapBytes.Length,
                    priority,
                    (IntPtr)mapPtr, mapBytes.Length,
                    (byte)blocking,
                    Generation);
                if (id == uint.MaxValue)
                    throw new InvalidOperationException(NativeErrors.Describe("Input context push failed"));
                _pushedContexts = true;
                return new InputContext(this, userIndex, id, map);
            }
        }
    }

    /// <summary>
    /// Ends the current session: drops its handlers, pops the contexts its
    /// scripts pushed and begins the next session. Runs at play exit and on
    /// every gameplay assembly reload.
    /// </summary>
    internal static void End()
    {
        InputSession ended = Current;
        Current = new InputSession(ended.Generation + 1);
        ended.HasEnded = true;
        ended.Handlers.Clear();
        if (!ended._pushedContexts)
            return;
        StatusCode status = NativeMethods.acacia_input_pop_session_contexts(ended.Generation);
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe("Input session context pop failed"));
    }
}
