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
    internal static unsafe void DrainAndDispatch()
    {
        if (!ManagedServiceStartGate.IsActive) return;
        int required = 0;
        int count = NativeMethods.acacia_input_drain_device_events(IntPtr.Zero, 0, IntPtr.Zero, 0, (IntPtr)(&required));
        if (count <= 0) return;
        InputDeviceEvent[] records = new InputDeviceEvent[count];
        byte[] utf8 = new byte[required];
        fixed (InputDeviceEvent* recordPtr = records)
        fixed (byte* utf8Ptr = utf8)
        {
            if (NativeMethods.acacia_input_drain_device_events((IntPtr)recordPtr, count,
                (IntPtr)utf8Ptr, required, (IntPtr)(&required)) != count || required != utf8.Length)
                throw new InvalidOperationException("Input device event batch changed while reading.");
        }
        InputHandlerTable table = InputSession.Current.Handlers;
        foreach (var record in records)
        {
            string name = RuntimeReferenceGuards.StrictUtf8.GetString(utf8, record.NameOffset, record.NameLen);
            var device = new InputDevice(record.DeviceId, new InputDeviceLayout(record.LayoutId),
                name, new PlatformUserId(record.PlatformUser));
            if (record.Kind == 2)
            {
                var invoker = new UnpairedInvoker(new(device, new InputControlPath(record.ControlId)));
                table.Dispatch(-1, 0, InputHandlerEvent.UnpairedDeviceUsed, ref invoker);
            }
            else if (record.Kind <= 1)
            {
                var invoker = new ChangedInvoker(new(device, (InputDeviceChangeKind)record.Kind));
                table.Dispatch(-1, 0, InputHandlerEvent.DeviceChanged, ref invoker);
            }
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
