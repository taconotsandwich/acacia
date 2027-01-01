using Acacia.Engine.Input;

namespace Acacia.Engine;

internal static class SchemeChangedDispatcher
{
    internal static void Register(InputUser user, InputSchemeChangedHandler? callback) =>
        InputEventSubscription.Add(user.Index, InputHandlerEvent.SchemeChanged, callback);

    internal static void Unregister(InputUser user, InputSchemeChangedHandler? callback) =>
        InputEventSubscription.Remove(user.Index, InputHandlerEvent.SchemeChanged, callback);

    internal static void DrainAndDispatch()
    {
        if (!ManagedServiceStartGate.IsActive)
            return;
        EngineEventDispatcher.DrainAndDispatch(EngineEventBlock.InputMask);
    }

    internal static void DispatchEvent(in FfiEngineEvent evt, ReadOnlySpan<byte> payload)
    {
        if (!ManagedServiceStartGate.IsActive)
            return;
        var reader = new ArenaSpanReader(payload);
        string previous = reader.ReadString();
        string current = reader.ReadString();
        var user = new InputUser(checked((int)evt.SourceId));
        var change = new ControlSchemeChanged(
            user,
            ControlScheme.FromName(previous),
            ControlScheme.FromName(current),
            ((ulong)evt.U321 << 32) | evt.U320
        );
        var invoker = new SchemeInvoker(change);
        InputSession.Current.Handlers.Dispatch(user.Index, 0, InputHandlerEvent.SchemeChanged, ref invoker);
    }

    internal static void DispatchBatch(ReadOnlySpan<ControlSchemeChanged> changes) =>
        DispatchBatch(InputSession.Current.Handlers, changes);

    private static void DispatchBatch(InputHandlerTable table, ReadOnlySpan<ControlSchemeChanged> changes)
    {
        foreach (ControlSchemeChanged change in changes)
        {
            var invoker = new SchemeInvoker(change);
            table.Dispatch(change.User.Index, 0, InputHandlerEvent.SchemeChanged, ref invoker);
        }
    }

    private readonly struct SchemeInvoker : IInputHandlerInvoker
    {
        private readonly ControlSchemeChanged _change;

        internal SchemeInvoker(ControlSchemeChanged change) => _change = change;

        public void Invoke(InputHandler handler) =>
            ((InputEventSubscription<InputSchemeChangedHandler>)handler).Callback(in _change);
    }
}
