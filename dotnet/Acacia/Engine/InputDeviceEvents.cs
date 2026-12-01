namespace Acacia.Engine;

public delegate void InputSchemeChangedHandler(in ControlSchemeChanged change);
public delegate void InputUnpairedDeviceHandler(in InputUnpairedDeviceUse use);
public readonly record struct InputUnpairedDeviceUse(InputDevice Device, InputControlPath Control);
public delegate void InputDeviceChangedHandler(in InputDeviceChange change);
public readonly record struct InputDeviceChange(InputDevice Device, InputDeviceChangeKind Kind);
public enum InputDeviceChangeKind : byte { Connected, Disconnected }

internal sealed class InputEventSubscription<T> : InputHandler where T : Delegate
{
    internal InputEventSubscription(T callback) : base(callback) => Callback = callback;
    internal T Callback { get; }
    internal override Delegate Delegate => Callback;
}

internal static class InputEventSubscription
{
    internal static void Add<T>(int user, InputHandlerEvent kind, T? callback) where T : Delegate
    {
        ArgumentNullException.ThrowIfNull(callback);
        InputSession.Current.Handlers.Add(user, 0, kind, new InputEventSubscription<T>(callback));
    }

    internal static void Remove<T>(int user, InputHandlerEvent kind, T? callback) where T : Delegate
    {
        if (callback is not null)
            InputSession.Current.Handlers.Remove(user, 0, kind, callback);
    }
}

internal static class InputDeviceEventDispatcher
{
    internal static void DrainAndDispatch()
    {
        if (!ManagedServiceStartGate.IsActive) return;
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
            new PlatformUserId(evt.SubjectU64));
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
