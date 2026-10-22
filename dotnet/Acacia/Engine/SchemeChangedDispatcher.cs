using System.Buffers.Binary;

namespace Acacia.Engine;

/// <summary>Routes native scheme change events to registered managed callbacks each frame.</summary>
internal static class SchemeChangedDispatcher
{
    private const int StackCapacity = 256;

    private static readonly List<Action<ControlSchemeChanged>> _callbacks = new();

    internal static void Register(Action<ControlSchemeChanged> callback) => _callbacks.Add(callback);

    internal static void Unregister(Action<ControlSchemeChanged> callback) => _callbacks.Remove(callback);

    internal static void ResetForPlayExit() => _callbacks.Clear();

    internal static unsafe void DrainAndDispatch()
    {
        byte* stackBuffer = stackalloc byte[StackCapacity];
        int required = NativeMethods.acacia_input_drain_scheme_changes((IntPtr)stackBuffer, StackCapacity);
        if (required < 0)
            throw new InvalidOperationException(NativeErrors.Describe("Input scheme change drain failed"));
        if (required == 0) return;
        if (required <= StackCapacity)
        {
            Dispatch(DecodeNames(new ReadOnlySpan<byte>(stackBuffer, required)));
            return;
        }

        // The changes did not fit, so the native side kept them: drain again
        // into a buffer of the size it asked for.
        byte[] heapBuffer = new byte[required];
        fixed (byte* heapPtr = heapBuffer)
        {
            int written = NativeMethods.acacia_input_drain_scheme_changes((IntPtr)heapPtr, heapBuffer.Length);
            if (written != required)
                throw new InvalidOperationException(NativeErrors.Describe("Input scheme change drain failed"));
        }
        Dispatch(DecodeNames(heapBuffer));
    }

    private static List<string> DecodeNames(ReadOnlySpan<byte> packed)
    {
        var names = new List<string>();
        while (packed.Length > 0)
        {
            if (packed.Length < sizeof(uint))
                throw new InvalidOperationException("Input scheme change record is truncated.");
            int length = checked((int)BinaryPrimitives.ReadUInt32LittleEndian(packed));
            packed = packed.Slice(sizeof(uint));
            if (length > packed.Length)
                throw new InvalidOperationException("Input scheme change record is truncated.");
            names.Add(InputGuards.StrictUtf8.GetString(packed.Slice(0, length)));
            packed = packed.Slice(length);
        }
        return names;
    }

    private static void Dispatch(List<string> names)
    {
        foreach (string name in names)
        {
            // Snapshot each event: changes to subscriptions apply to the next event.
            Action<ControlSchemeChanged>[] callbacks = _callbacks.ToArray();
            var evt = new ControlSchemeChanged(new ControlScheme(name));
            foreach (Action<ControlSchemeChanged> callback in callbacks)
                callback(evt);
        }
    }
}
