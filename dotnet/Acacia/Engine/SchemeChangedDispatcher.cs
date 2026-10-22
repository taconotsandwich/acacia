using System.Buffers.Binary;

namespace Acacia.Engine;

internal static class SchemeChangedDispatcher
{
    private const int StackCapacity = 256;

    private static readonly List<Action<ControlSchemeChanged>> _callbacks = new();
    internal static void Register(Action<ControlSchemeChanged> callback) => _callbacks.Add(callback);
    internal static void Unregister(Action<ControlSchemeChanged> callback) => _callbacks.Remove(callback);
    internal static void ResetForPlayExit() => _callbacks.Clear();

    internal static unsafe void DrainAndDispatch()
    {
        if (!ManagedServiceStartGate.IsActive) return;
        int required = 0;
        int count = NativeMethods.acacia_input_drain_scheme_changes(
            0, IntPtr.Zero, 0, IntPtr.Zero, 0, (IntPtr)(&required));
        if (count <= 0) return;
        SchemeChange[] records = new SchemeChange[count];
        byte[] utf8 = new byte[required];
        fixed (SchemeChange* recordPtr = records)
        fixed (byte* utf8Ptr = utf8)
        {
            int written = NativeMethods.acacia_input_drain_scheme_changes(
                0, (IntPtr)recordPtr, records.Length, (IntPtr)utf8Ptr, utf8.Length, (IntPtr)(&required));
            if (written != records.Length || required != utf8.Length)
                throw new InvalidOperationException("Input scheme change batch changed during dispatch.");
        }
        ControlSchemeChanged[] changes = new ControlSchemeChanged[count];
        for (int index = 0; index < records.Length; index++)
        {
            SchemeChange record = records[index];
            string previous = Encoding.UTF8.GetString(utf8, record.PreviousOffset, record.PreviousLen);
            string current = Encoding.UTF8.GetString(utf8, record.CurrentOffset, record.CurrentLen);
            changes[index] = new ControlSchemeChanged(new ControlScheme(previous), new ControlScheme(current));
        }
        DispatchBatch(changes);
    }

    internal static void DispatchBatch(ReadOnlySpan<ControlSchemeChanged> changes)
    {
        foreach (ControlSchemeChanged change in changes)
        {
            Action<ControlSchemeChanged>[] callbacks = _callbacks.ToArray();
            foreach (Action<ControlSchemeChanged> callback in callbacks)
                if (_callbacks.Contains(callback)) callback(change);
        }
    }
}
