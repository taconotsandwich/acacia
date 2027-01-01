#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_INPUT || ACACIA_ENGINE_PACKAGE_ACACIA_NETWORKING
using Acacia.Engine.Input;
#endif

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

    private readonly record struct ActionWrite(InputUser User, InputAction<InputValue> Action, InputValue Value);

    private List<ActionWrite> _pendingActions = new(),
        _readyActions = new();
    internal ulong Handle => _handle;

    internal void QueueAction(InputUser user, InputAction<InputValue> action, InputValue value)
    {
        lock (_gate)
        {
            ObjectDisposedException.ThrowIf(_closed, this);
            if (_resolution != InputResolution.Actions)
                throw new InvalidOperationException("Only action-mode providers write actions.");
            if (user.Index < 0 || action.Id.Value == 0 || action.ValueType.Kind != value.Kind)
                throw new ArgumentException("The user, action and value must identify a declared action.");
            _pendingActions.Add(new(user, action, value));
        }
    }

    private unsafe void FlushActions()
    {
        foreach (var write in _readyActions)
        {
            var value = InputEventWriter.NativeValue(write.Value);
            write.Value.TryGetCustom(write.Value.CustomTypeId, write.Value.CustomSchemaHash, out var payload);
            fixed (byte* bytes = payload.Span)
            {
                var status = NativeMethods.acacia_input_provider_write_action(
                    _handle,
                    write.User.Index,
                    write.Action.Id.Value,
                    (IntPtr)(&value),
                    (IntPtr)bytes
                );
                // The user or its pairing may have ended after a background write.
                if (status != StatusCode.InvalidHandle)
                    Check(status);
            }
        }
    }

    internal unsafe bool TakeMaps(out InputUser user, out IReadOnlyList<InputActionMap> maps)
    {
        user = default;
        maps = Array.Empty<InputActionMap>();
        int count = NativeMethods.acacia_input_provider_take_maps(_handle, IntPtr.Zero, IntPtr.Zero, 0);
        if (count < 0)
            return false;
        ulong[] ids = new ulong[count];
        int index;
        fixed (ulong* ptr = ids)
            if (NativeMethods.acacia_input_provider_take_maps(_handle, (IntPtr)(&index), (IntPtr)ptr, count) != count)
                throw new InvalidOperationException("Provider map notification changed while reading.");
        var values = new InputActionMap[count];
        for (int i = 0; i < count; i++)
            values[i] = new(ids[i], MapName(ids[i]));
        user = new(index);
        maps = Array.AsReadOnly(values);
        return true;
    }

    private static unsafe string MapName(ulong id)
    {
        int length = NativeMethods.acacia_input_provider_map_name(id, IntPtr.Zero, 0);
        if (length <= 0)
            return string.Empty;
        byte[] bytes = new byte[length];
        fixed (byte* ptr = bytes)
            if (NativeMethods.acacia_input_provider_map_name(id, (IntPtr)ptr, length) != length)
                throw new InvalidOperationException("Input map changed while reading.");
        return RuntimeReferenceGuards.StrictUtf8.GetString(bytes);
    }

    internal unsafe void RefreshDisplay(InputDeviceProvider provider)
    {
        var snapshot = _snapshot;
        foreach (var state in snapshot)
        {
            foreach (var control in state.Controls)
            {
                if (!Owns(state.Device))
                    break;
                string? label = provider.DisplayName(state.Device, control.Path);
                if (!Owns(state.Device))
                    break;
                Guid? glyph = null;
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_RENDERING
                var providerGlyph = provider.Glyph(state.Device, control.Path);
                if (!Owns(state.Device))
                    break;
                if (providerGlyph is { IsEmpty: false } asset)
                    glyph = asset.Id.Value;
#endif
                if (state.Display.TryGetValue(control.Path, out var old) && old == (label, glyph))
                    continue;
                byte[]? bytes = label == null ? null : RuntimeReferenceGuards.StrictUtf8.GetBytes(label + "\0");
                FfiAssetRef nativeGlyph = glyph is { } id ? FfiAssetRef.FromGuid(id) : default;
                fixed (byte* ptr = bytes)
                    Check(
                        NativeMethods.acacia_input_provider_display(
                            _handle,
                            state.Device.Id.Value,
                            control.Path.Id,
                            (IntPtr)ptr,
                            bytes == null ? 0 : bytes.Length - 1,
                            glyph.HasValue ? (IntPtr)(&nativeGlyph) : IntPtr.Zero
                        )
                    );
                state.Display[control.Path] = (label, glyph);
            }
        }
    }

    internal unsafe void DispatchRumbles(InputDeviceProvider provider)
    {
        var snapshot = _snapshot;
        foreach (var state in snapshot)
        {
            InputProviderRumble value;
            while (
                Owns(state.Device)
                && NativeMethods.acacia_input_provider_take_rumble(_handle, state.Device.Id.Value, (IntPtr)(&value))
                    != 0
            )
                provider.Rumble(state.Device, new(value.Low, value.High, TimeSpan.FromSeconds(value.Duration)));
        }
    }

    internal void StopRumbles(InputDeviceProvider provider)
    {
        var snapshot = _snapshot;
        foreach (var state in snapshot)
            if (Owns(state.Device))
                provider.Rumble(state.Device, default);
    }
}
