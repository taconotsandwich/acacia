namespace Acacia.Engine.Input;

public readonly struct InputControl
{
    internal InputControl(
        InputDevice device,
        InputControlPath path,
        InputValueKind valueKind,
        InputControlBindingKind bindingKind,
        ulong customTypeId,
        ulong customSchemaHash
    )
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
            if (count <= 0)
                return Array.Empty<InputUsage>();
            uint[] ids = new uint[count];
            fixed (uint* ptr = ids)
            {
                if (
                    NativeMethods.acacia_input_device_control_usages(Device.Id.Value, Path.Id, (IntPtr)ptr, count)
                    != count
                )
                    throw new InvalidOperationException("Input usages changed while reading.");
            }
            return Array.AsReadOnly(Array.ConvertAll(ids, id => new InputUsage(id)));
        }
    }

    private bool ReadEdge(bool started)
    {
        if (ValueKind != InputValueKind.Button)
            throw new InvalidOperationException($"Input control '{Path}' does not support button-frame queries.");
        return NativeMethods.acacia_input_device_control_edge(Device.Id.Value, Path.Id, started ? (byte)1 : (byte)0)
            != 0;
    }
}
