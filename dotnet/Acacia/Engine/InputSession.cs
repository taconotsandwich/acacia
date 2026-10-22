namespace Acacia.Engine;

/// <summary>
/// The input state owned by the running scripts. Native contexts pushed through
/// <see cref="Input.PushContext"/> are tagged with the session generation, so
/// ending the session pops every one of them, whatever happened to the managed
/// handles.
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

    internal InputContext PushContext(int userIndex, InputContextOptions options)
    {
        byte[] nameBytes = InputGuards.StrictUtf8.GetBytes(options.Name);
        byte[] mapBytes = InputGuards.StrictUtf8.GetBytes(options.Map.Name);

        unsafe
        {
            fixed (byte* namePtr = nameBytes)
            fixed (byte* mapPtr = mapBytes)
            {
                uint id = NativeMethods.acacia_input_push_context(
                    userIndex, (IntPtr)namePtr, nameBytes.Length,
                    options.Priority,
                    (IntPtr)mapPtr, mapBytes.Length,
                    (byte)options.Blocking,
                    Generation);
                if (id == uint.MaxValue)
                    throw new InvalidOperationException(NativeErrors.Describe("Input context push failed"));
                _pushedContexts = true;
                return new InputContext(userIndex, id, this);
            }
        }
    }

    /// <summary>
    /// Ends the current session: pops the contexts its scripts pushed and begins
    /// the next session. Runs at play exit and on every gameplay assembly reload.
    /// </summary>
    internal static void End()
    {
        InputSession ended = Current;
        Current = new InputSession(ended.Generation + 1);
        ended.HasEnded = true;
        Input.ResetForPlayExit();
        InputCallbackDispatcher.ResetForPlayExit();
        SchemeChangedDispatcher.ResetForPlayExit();
        if (!ended._pushedContexts)
            return;
        StatusCode status = NativeMethods.acacia_input_pop_session_contexts(ended.Generation);
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe("Input session context pop failed"));
    }
}
