using Acacia.Engine.Input;

namespace Acacia.Engine;

internal static class InputRebindDispatcher
{
    internal static void DrainAndDispatch()
    {
        if (!ManagedServiceStartGate.IsActive)
            return;
        InputSession session = InputSession.Current;
        var finished = session.TakeFinishedRebinds();
        if (finished is null)
            return;
        foreach (var operation in finished)
        {
            if (session.HasEnded)
                break;
            var invoker = new RebindInvoker(new(operation));
            session.Handlers.Dispatch(operation.Slot.User.Index, 0, InputHandlerEvent.RebindFinished, ref invoker);
        }
    }

    private readonly struct RebindInvoker(InputRebind rebind) : IInputHandlerInvoker
    {
        public void Invoke(InputHandler handler) =>
            ((InputEventSubscription<InputRebindHandler>)handler).Callback(in rebind);
    }
}
