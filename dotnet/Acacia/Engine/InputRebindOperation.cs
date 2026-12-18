using Acacia.Engine.Input;

namespace Acacia.Engine;

internal sealed class InputRebindOperation
{
    internal InputSession Session { get; }
    internal InputBindingSlot Slot { get; }
    internal ulong Handle { get; }
    internal InputRebindStatus Status { get; private set; }
    internal InputControlPath Candidate { get; private set; }
    internal InputBindingSlot SwappedWith { get; private set; }

    internal InputRebindOperation(InputSession session, InputBindingSlot slot, ulong handle)
    {
        Session = session;
        Slot = slot;
        Handle = handle;
    }

    internal unsafe void Refresh()
    {
        if (Status != InputRebindStatus.Listening)
            return;
        InputRebindState state = default;
        if (
            Session.HasEnded
            || NativeMethods.acacia_input_rebind_get_state(Slot.User.Index, Handle, (IntPtr)(&state)) == 0
        )
        {
            Status = InputRebindStatus.Canceled;
            return;
        }
        Status = (InputRebindStatus)state.Status;
        Candidate = new(state.Candidate);
        SwappedWith = new(state.Swapped);
    }

    internal void Cancel()
    {
        if (Status != InputRebindStatus.Listening)
            return;
        _ = NativeMethods.acacia_input_rebind_cancel(Slot.User.Index, Handle);
        Refresh();
    }
}
