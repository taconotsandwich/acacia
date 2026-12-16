namespace Acacia.Engine;

internal sealed partial class InputProviderContext
{
    private sealed class DeviceState
    {
        internal DeviceState(InputDevice device)
        {
            Device = device;
            Controls = device.Controls.ToArray();
            Kinds = Controls.ToDictionary(control => control.Path, control => control.ValueKind);
        }

        internal readonly InputDevice Device;
        internal readonly InputControl[] Controls;
        internal readonly Dictionary<InputControlPath, InputValueKind> Kinds;
        internal readonly Dictionary<InputControlPath, (string? Label, Guid? Glyph)> Display = new();
    }

    private readonly record struct WriteEvent(InputDevice Device, InputControlPath Path, InputValue Value);

    private readonly object _gate = new();
    private readonly int _thread = System.Environment.CurrentManagedThreadId;
    private readonly Dictionary<uint, DeviceState> _devices = new();
    private DeviceState[] _snapshot = Array.Empty<DeviceState>();
    private List<WriteEvent> _pending = new(),
        _ready = new();
    private bool _closed;
    private readonly ulong _handle;

    private readonly InputResolution _resolution;

    internal unsafe InputProviderContext(InputResolution resolution)
    {
        if (!EnumGuards.IsDefined(resolution))
            throw new ArgumentOutOfRangeException(nameof(resolution));
        _resolution = resolution;
        _handle = NativeMethods.acacia_input_provider_create((byte)resolution, InputProviderRuntime.PanelCallback);
        if (_handle == 0)
            throw new InvalidOperationException("Input provider could not start.");
        Events = new InputEventWriter(this);
    }

    internal InputEventWriter Events { get; }
    internal bool IsClosed
    {
        get
        {
            lock (_gate)
                return _closed;
        }
    }

    public unsafe InputDevice AddDevice(in InputDeviceDescription description)
    {
        RequireMain();
        if (!description.Layout.IsValid)
            throw new ArgumentException("Device layout is invalid.", nameof(description));
        ArgumentException.ThrowIfNullOrWhiteSpace(description.Name);
        byte[] name = RuntimeReferenceGuards.StrictUtf8.GetBytes(description.Name);
        uint id;
        fixed (byte* ptr = name)
            Check(
                NativeMethods.acacia_input_provider_add_device(
                    _handle,
                    description.Layout.Id,
                    (IntPtr)ptr,
                    name.Length,
                    description.PlatformUser.Value,
                    (IntPtr)(&id)
                )
            );
        var device = new InputDevice(id, description.Layout, description.Name, description.PlatformUser);
        lock (_gate)
        {
            _devices.Add(id, new DeviceState(device));
            _snapshot = _devices.Values.ToArray();
        }
        return device;
    }

    public void RemoveDevice(InputDevice device)
    {
        RequireMain();
        lock (_gate)
        {
            RequireDevice(device);
            Check(NativeMethods.acacia_input_provider_remove_device(_handle, device.Id.Value));
            _devices.Remove(device.Id.Value);
            _snapshot = _devices.Values.ToArray();
            _pending.RemoveAll(write => write.Device == device);
        }
    }

    public void SetUsage(InputDevice device, InputUsage usage, InputControlPath control)
    {
        RequireMain();
        lock (_gate)
        {
            var state = RequireDevice(device);
            if (usage.IsNone || !state.Kinds.ContainsKey(control))
                throw new ArgumentException("Usage and control must be declared for this device.");
            Check(NativeMethods.acacia_input_provider_usage(_handle, device.Id.Value, usage.Id, control.Id));
        }
    }

    internal void Queue(InputDevice device, InputControlPath control, InputValue value)
    {
        lock (_gate)
        {
            ObjectDisposedException.ThrowIf(_closed, this);
            var state = RequireDevice(device);
            if (!state.Kinds.TryGetValue(control, out var kind) || kind != value.Kind)
                throw new ArgumentException("The value must match a control declared for this device.");
            _pending.Add(new(device, control, value));
        }
    }

    internal unsafe void Flush()
    {
        RequireMain();
        lock (_gate)
        {
            (_pending, _ready) = (_ready, _pending);
            (_pendingActions, _readyActions) = (_readyActions, _pendingActions);
        }
        try
        {
            foreach (var write in _ready)
            {
                if (!Owns(write.Device))
                    continue;
                var value = InputEventWriter.NativeValue(write.Value);
                Check(
                    NativeMethods.acacia_input_provider_write(
                        _handle,
                        write.Device.Id.Value,
                        write.Path.Id,
                        (IntPtr)(&value)
                    )
                );
            }
            FlushActions();
        }
        finally
        {
            _ready.Clear();
            _readyActions.Clear();
        }
    }

    internal void Close()
    {
        lock (_gate)
        {
            if (_closed)
                return;
            _closed = true;
            _pending.Clear();
            _pendingActions.Clear();
            _readyActions.Clear();
            _devices.Clear();
            _snapshot = Array.Empty<DeviceState>();
        }
        Check(NativeMethods.acacia_input_provider_close(_handle));
    }

    private void RequireMain()
    {
        if (System.Environment.CurrentManagedThreadId != _thread)
            throw new InvalidOperationException("Device administration runs on the provider thread.");
        ObjectDisposedException.ThrowIf(IsClosed, this);
    }

    private DeviceState RequireDevice(InputDevice device) =>
        _devices.TryGetValue(device.Id.Value, out var state) && state.Device == device
            ? state
            : throw new ArgumentException("Device belongs to another provider or was removed.", nameof(device));

    private bool Owns(InputDevice device)
    {
        lock (_gate)
            return !_closed && _devices.ContainsKey(device.Id.Value);
    }

    private static void Check(StatusCode status)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe("Input provider operation failed", status));
    }
}
