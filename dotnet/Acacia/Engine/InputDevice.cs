namespace Acacia.Engine;

public enum InputControlBindingKind : byte { None = 0, Button = 1, Axis = 2, Vector2 = 3 }
public readonly record struct InputDeviceId(uint Value);
public readonly record struct PlatformUserId(ulong Value)
{
    public bool IsNone => Value == 0;
}

public readonly partial struct InputDevice : IEquatable<InputDevice>
{
    internal InputDevice(uint id, InputDeviceLayout layout, string name, PlatformUserId platformUser)
    {
        Id = new(id);
        Layout = layout;
        Name = name;
        PlatformUser = platformUser;
    }

    public InputDeviceId Id { get; }
    public InputDeviceLayout Layout { get; }
    public bool Is(InputDeviceLayout layout) => Layout.Is(layout);
    public string Name { get; }
    public PlatformUserId PlatformUser { get; }
    public bool IsConnected => Layout.IsValid && NativeMethods.acacia_input_device_connected(Id.Value) != 0;
    public bool TryGetUser(out InputUser user)
    {
        int index = Layout.IsValid ? NativeMethods.acacia_input_device_user(Id.Value) : -1;
        user = index >= 0 ? new(index) : default;
        return index >= 0;
    }
    public IReadOnlyList<InputControl> Controls => Layout.IsValid ? Input.ReadDeviceControls(this) : Array.Empty<InputControl>();
    public bool Equals(InputDevice other) => Id == other.Id && Layout.IsValid == other.Layout.IsValid;
    public override bool Equals(object? other) => other is InputDevice device && Equals(device);
    public override int GetHashCode() => HashCode.Combine(Id, Layout.IsValid);
    public static bool operator ==(InputDevice a, InputDevice b) => a.Equals(b);
    public static bool operator !=(InputDevice a, InputDevice b) => !a.Equals(b);
}

public readonly struct InputControl
{
    internal InputControl(InputDevice device, InputControlPath path, InputValueKind valueKind,
        InputControlBindingKind bindingKind, ulong customTypeId, ulong customSchemaHash)
    {
        InputGuards.RequireValueKind(valueKind, nameof(valueKind));
        InputGuards.RequireBindingKind(bindingKind, nameof(bindingKind));
        Device = device;
        Path = path;
        ValueKind = valueKind;
        BindingKind = bindingKind;
        CustomTypeId = customTypeId;
        CustomSchemaHash = customSchemaHash;
    }

    public InputControlPath Path { get; }
    public string Name => Path.ControlName;
    public InputDevice Device { get; }
    public InputValueKind ValueKind { get; }
    public InputControlBindingKind BindingKind { get; }
    public bool IsRebindable => BindingKind != InputControlBindingKind.None;
    public ulong CustomTypeId { get; }
    public ulong CustomSchemaHash { get; }
    public InputValue Value => Input.ReadDeviceControlValue(Device, Path);
    public bool IsActuated => Value.IsActuated;
    public bool StartedThisFrame => ReadEdge(true);
    public bool CanceledThisFrame => ReadEdge(false);

    public unsafe IReadOnlyList<InputUsage> Usages
    {
        get
        {
            int count = NativeMethods.acacia_input_device_control_usages(Device.Id.Value, Path.Id, IntPtr.Zero, 0);
            if (count <= 0) return Array.Empty<InputUsage>();
            uint[] ids = new uint[count];
            fixed (uint* ptr = ids)
            {
                if (NativeMethods.acacia_input_device_control_usages(Device.Id.Value, Path.Id, (IntPtr)ptr, count) != count)
                    throw new InvalidOperationException("Input usages changed while reading.");
            }
            return Array.AsReadOnly(Array.ConvertAll(ids, id => new InputUsage(id)));
        }
    }

    private bool ReadEdge(bool started)
    {
        if (ValueKind != InputValueKind.Button)
            throw new InvalidOperationException($"Input control '{Path}' does not support button-frame queries.");
        return NativeMethods.acacia_input_device_control_edge(Device.Id.Value, Path.Id, started ? (byte)1 : (byte)0) != 0;
    }
}
