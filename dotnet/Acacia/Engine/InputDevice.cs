using System.Numerics;
using System.Text;

namespace Acacia.Engine;

/// <summary>The binding/listening shape a control can participate in during interactive rebinding.</summary>
public enum InputControlBindingKind : byte
{
    None = 0,
    Button = 1,
    Axis = 2,
    Vector2 = 3,
}

/// <summary>A raw input device visible to managed code.</summary>
public readonly struct InputDevice
{
    internal InputDevice(uint id, string type, string name)
    {
        Id = id;
        Type = type;
        Name = name;
    }

    /// <summary>The stable provider device ID.</summary>
    public uint Id { get; }

    /// <summary>The provider device type, such as "Keyboard", "Mouse", "Gamepad", or a custom provider type.</summary>
    public string Type { get; }

    /// <summary>The display name reported by the provider.</summary>
    public string Name { get; }

    /// <summary>The controls reported by the provider for this device.</summary>
    public IReadOnlyList<InputControl> Controls => Input.ReadDeviceControls(this);

    /// <summary>Returns a raw control handle, inferring its value kind for built-in devices.</summary>
    public InputControl GetControl(string name)
    {
        foreach (InputControl control in Controls)
        {
            if (control.Name == name)
                return control;
        }

        InputValueKind valueKind = InferValueKind(Type, name);
        return new InputControl(this, name, valueKind, InferBindingKind(Type, name), 0UL, 0UL);
    }

    /// <summary>Returns a raw control handle with an explicit value kind.</summary>
    public InputControl GetControl(string name, InputValueKind valueKind) =>
        new(this, name, valueKind, BindingKindFromValueKind(valueKind), 0UL, 0UL);

    /// <summary>Returns a raw control handle with an editor-declared value schema.</summary>
    public InputControl GetControl<T>(string name, InputValueType<T> valueType) =>
        new(
            this,
            name,
            valueType.Kind,
            BindingKindFromValueKind(valueType.Kind),
            valueType.TypeId,
            valueType.SchemaHash);

    private static InputValueKind InferValueKind(string deviceType, string controlName)
    {
        if (deviceType == "Mouse")
        {
            return controlName is "Position" or "Delta" or "ScrollDelta"
                ? InputValueKind.Vector2
                : InputValueKind.Button;
        }

        if (deviceType == "Gamepad")
        {
            if (controlName is "LeftStick" or "RightStick" or "Dpad")
                return InputValueKind.Vector2;

            return controlName.EndsWith("X", StringComparison.Ordinal)
                || controlName.EndsWith("Y", StringComparison.Ordinal)
                || controlName.EndsWith("Trigger", StringComparison.Ordinal)
                    ? InputValueKind.Axis
                    : InputValueKind.Button;
        }

        return deviceType == "Keyboard" ? InputValueKind.Button : InputValueKind.None;
    }

    private static InputControlBindingKind InferBindingKind(string deviceType, string controlName)
    {
        if (deviceType == "Mouse" && controlName is "Position")
            return InputControlBindingKind.None;

        return BindingKindFromValueKind(InferValueKind(deviceType, controlName));
    }

    private static InputControlBindingKind BindingKindFromValueKind(InputValueKind valueKind)
    {
        return valueKind switch
        {
            InputValueKind.Button => InputControlBindingKind.Button,
            InputValueKind.Axis => InputControlBindingKind.Axis,
            InputValueKind.Vector2 => InputControlBindingKind.Vector2,
            _ => InputControlBindingKind.None,
        };
    }
}

/// <summary>A raw input control on an input device.</summary>
public readonly struct InputControl
{
    private readonly InputDevice _device;
    private readonly string _name;

    internal InputControl(
        InputDevice device,
        string name,
        InputValueKind valueKind,
        InputControlBindingKind bindingKind,
        ulong customTypeId,
        ulong customSchemaHash)
    {
        _device = device;
        _name = name;
        ValueKind = valueKind;
        BindingKind = bindingKind;
        CustomTypeId = customTypeId;
        CustomSchemaHash = customSchemaHash;
    }

    /// <summary>The provider control path, such as "Keyboard/Space" or "VRController/Left/Trigger".</summary>
    public string Path => $"{_device.Type}/{_name}";

    /// <summary>The provider control name within the device.</summary>
    public string Name => _name;

    /// <summary>The device that owns this control.</summary>
    public InputDevice Device => _device;

    /// <summary>The value shape reported or requested for this control.</summary>
    public InputValueKind ValueKind { get; }

    /// <summary>The interactive binding shape. None means the control is readable but skipped by rebinding.</summary>
    public InputControlBindingKind BindingKind { get; }

    /// <summary>Whether the control can be selected by interactive rebinding.</summary>
    public bool IsRebindable => BindingKind != InputControlBindingKind.None;

    /// <summary>The editor-declared custom value type id, or 0 for built-in controls.</summary>
    public ulong CustomTypeId { get; }

    /// <summary>The editor-declared custom schema hash, or 0 for built-in controls.</summary>
    public ulong CustomSchemaHash { get; }

    /// <summary>The current raw value of the control.</summary>
    public InputValue Value => ReadValue();

    /// <summary>Whether this button-like control started actuating this frame.</summary>
    public bool StartedThisFrame => ReadButton(NativeButtonQuery.Started);

    /// <summary>Whether this control is currently actuated.</summary>
    public bool IsActuated => Value.IsActuated;

    /// <summary>Whether this button-like control stopped actuating this frame.</summary>
    public bool CanceledThisFrame => ReadButton(NativeButtonQuery.Canceled);

    private InputValue ReadValue()
    {
        return _device.Type switch
        {
            "Keyboard" => InputValue.FromButton(ReadKeyboard(_name, NativeMethods.acacia_input_keyboard_is_held)),
            "Mouse" => ReadMouseValue(),
            "Gamepad" => ReadGamepadValue(),
            _ => Input.ReadControlValue(Path, CustomTypeId, CustomSchemaHash),
        };
    }

    private InputValue ReadMouseValue()
    {
        return _name switch
        {
            "Position" => InputValue.FromVector2(ReadMouseVector(NativeMethods.acacia_input_mouse_position)),
            "Delta" => InputValue.FromVector2(ReadMouseVector(NativeMethods.acacia_input_mouse_delta)),
            "ScrollDelta" => InputValue.FromVector2(ReadMouseVector(NativeMethods.acacia_input_mouse_scroll_delta)),
            _ => InputValue.FromButton(ReadMouse(_name, NativeMethods.acacia_input_mouse_is_held)),
        };
    }

    private InputValue ReadGamepadValue()
    {
        int index = GamepadIndex;
        if (ValueKind == InputValueKind.Axis)
            return InputValue.FromAxis(ReadGamepadAxis(index, _name));
        if (ValueKind == InputValueKind.Vector2)
            return InputValue.FromVector2(ReadGamepadVector(index, _name));
        return InputValue.FromButton(ReadGamepadButton(index, _name, NativeMethods.acacia_input_gamepad_is_held));
    }

    private bool ReadButton(NativeButtonQuery query)
    {
        return _device.Type switch
        {
            "Keyboard" => query switch
            {
                NativeButtonQuery.Started => ReadKeyboard(_name, NativeMethods.acacia_input_keyboard_is_down),
                NativeButtonQuery.Canceled => ReadKeyboard(_name, NativeMethods.acacia_input_keyboard_is_up),
                _ => ReadKeyboard(_name, NativeMethods.acacia_input_keyboard_is_held),
            },
            "Mouse" when _name is not ("Position" or "Delta" or "ScrollDelta") => query switch
            {
                NativeButtonQuery.Started => ReadMouse(_name, NativeMethods.acacia_input_mouse_is_down),
                NativeButtonQuery.Canceled => ReadMouse(_name, NativeMethods.acacia_input_mouse_is_up),
                _ => ReadMouse(_name, NativeMethods.acacia_input_mouse_is_held),
            },
            "Gamepad" when ValueKind == InputValueKind.Button => query switch
            {
                NativeButtonQuery.Started => ReadGamepadButton(GamepadIndex, _name, NativeMethods.acacia_input_gamepad_is_down),
                NativeButtonQuery.Canceled => ReadGamepadButton(GamepadIndex, _name, NativeMethods.acacia_input_gamepad_is_up),
                _ => ReadGamepadButton(GamepadIndex, _name, NativeMethods.acacia_input_gamepad_is_held),
            },
            _ => false,
        };
    }

    private int GamepadIndex => _device.Id >= 100 ? checked((int)(_device.Id - 100)) : 0;

    private static unsafe bool ReadKeyboard(string control, Func<IntPtr, int, byte> query)
    {
        byte[] bytes = Encoding.UTF8.GetBytes(control);
        fixed (byte* ptr = bytes)
            return query((IntPtr)ptr, bytes.Length) != 0;
    }

    private static unsafe bool ReadMouse(string control, Func<IntPtr, int, byte> query)
    {
        byte[] bytes = Encoding.UTF8.GetBytes(control);
        fixed (byte* ptr = bytes)
            return query((IntPtr)ptr, bytes.Length) != 0;
    }

    private static unsafe bool ReadGamepadButton(int index, string control, Func<int, IntPtr, int, byte> query)
    {
        byte[] bytes = Encoding.UTF8.GetBytes(control);
        fixed (byte* ptr = bytes)
            return query(index, (IntPtr)ptr, bytes.Length) != 0;
    }

    private static unsafe float ReadGamepadAxis(int index, string control)
    {
        byte[] bytes = Encoding.UTF8.GetBytes(control);
        fixed (byte* ptr = bytes)
            return NativeMethods.acacia_input_gamepad_axis(index, (IntPtr)ptr, bytes.Length);
    }

    private static Vector2 ReadGamepadVector(int index, string control)
    {
        return control switch
        {
            "LeftStick" => new Vector2(ReadGamepadAxis(index, "LeftStickX"), ReadGamepadAxis(index, "LeftStickY")),
            "RightStick" => new Vector2(ReadGamepadAxis(index, "RightStickX"), ReadGamepadAxis(index, "RightStickY")),
            "Dpad" => new Vector2(ReadGamepadAxis(index, "DpadX"), ReadGamepadAxis(index, "DpadY")),
            _ => new Vector2(ReadGamepadAxis(index, control), 0f),
        };
    }

    private static unsafe Vector2 ReadMouseVector(Func<IntPtr, StatusCode> query)
    {
        Vec2 value;
        query((IntPtr)(&value));
        return new Vector2(value.X, value.Y);
    }

    private enum NativeButtonQuery
    {
        Started,
        Held,
        Canceled,
    }
}
