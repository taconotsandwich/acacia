using Acacia.Engine.Input;

namespace Acacia.Engine;

internal static class InputDeviceEventDispatcher
{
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
        string name = reader.ReadString();
        var device = new InputDevice(
            checked((uint)evt.SourceId),
            new InputDeviceLayout(checked((uint)evt.TargetId)),
            name,
            PlatformUserId.FromNative(evt.SubjectU64)
        );
        InputHandlerTable table = InputSession.Current.Handlers;
        if (evt.EventId == EngineEventId.InputUnpairedDeviceUse)
        {
            var invoker = new UnpairedInvoker(new(device, new InputControlPath(evt.U320)));
            table.Dispatch(-1, 0, InputHandlerEvent.UnpairedDeviceUsed, ref invoker);
        }
        else if (evt.EventId == EngineEventId.InputDeviceConnected)
        {
            var invoker = new ChangedInvoker(new(device, InputDeviceChangeKind.Connected));
            table.Dispatch(-1, 0, InputHandlerEvent.DeviceChanged, ref invoker);
        }
        else if (evt.EventId == EngineEventId.InputDeviceDisconnected)
        {
            var invoker = new ChangedInvoker(new(device, InputDeviceChangeKind.Disconnected));
            table.Dispatch(-1, 0, InputHandlerEvent.DeviceChanged, ref invoker);
        }
    }

    private readonly struct ChangedInvoker : IInputHandlerInvoker
    {
        private readonly InputDeviceChange _change;

        internal ChangedInvoker(InputDeviceChange change) => _change = change;

        public void Invoke(InputHandler handler) =>
            ((InputEventSubscription<InputDeviceChangedHandler>)handler).Callback(in _change);
    }

    private readonly struct UnpairedInvoker : IInputHandlerInvoker
    {
        private readonly InputUnpairedDeviceUse _use;

        internal UnpairedInvoker(InputUnpairedDeviceUse use) => _use = use;

        public void Invoke(InputHandler handler) =>
            ((InputEventSubscription<InputUnpairedDeviceHandler>)handler).Callback(in _use);
    }
}
