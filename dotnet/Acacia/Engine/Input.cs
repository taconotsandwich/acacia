using System.Collections.ObjectModel;
namespace Acacia.Engine;

/// <summary>Provides the action-first input API used by generated action maps.</summary>
public static class Input
{
    /// <summary>
    /// Lists action event handlers by user, action and event, preserving the
    /// dispatch order within each event. Disabled owners remain listed.
    /// </summary>
    public static IReadOnlyList<InputHandlerInfo> GetHandlers() => InputSession.Current.Handlers.Snapshot();

    /// <summary>The current input frame number.</summary>
    public static ulong FrameNumber => NativeMethods.acacia_input_get_frame_number();

    /// <summary>The elapsed time in the current input frame.</summary>
    public static TimeSpan FrameTime
    {
        get
        {
            double seconds = NativeMethods.acacia_input_get_frame_delta();
            InputGuards.RequireFinite(seconds, nameof(FrameTime));
            if (seconds < 0.0)
                throw new InvalidOperationException("Input frame delta must be non-negative.");
            return TimeSpan.FromSeconds(seconds);
        }
    }

    /// <summary>The primary local user. It always exists.</summary>
    public static InputUser PrimaryUser => new(0);

    /// <summary>The currently active control scheme.</summary>
    public static ControlScheme ActiveScheme => ControlScheme.FromName(ReadActiveScheme());

    /// <summary>Current devices reported by registered native input providers.</summary>
    public static IReadOnlyList<InputDevice> Devices
    {
        get
        {
            int count = NativeMethods.acacia_input_device_count();
            if (count < 0)
                throw new InvalidOperationException("Input device count read failed.");
            if (count == 0)
                return Array.Empty<InputDevice>();

            var devices = new List<InputDevice>(count);
            for (int i = 0; i < count; i++)
            {
                uint id = NativeMethods.acacia_input_device_id(i);
                if (id == uint.MaxValue)
                    throw new InvalidOperationException($"Input device id read failed at index {i}.");

                string type = ReadDeviceString(id, NativeMethods.acacia_input_device_type);
                string name = ReadDeviceString(id, NativeMethods.acacia_input_device_name);
                var platformUser = new PlatformUserId(NativeMethods.acacia_input_device_platform_user(id));
                devices.Add(new InputDevice(id, type, name, platformUser));
            }
            return new ReadOnlyCollection<InputDevice>(devices);
        }
    }

    /// <summary>
    /// Begins taking text: the main window's input method stays on until the
    /// session is disposed or the running scripts end. While a UI field has
    /// focus, the field's caret places the candidates.
    /// </summary>
    public static TextInputSession BeginTextInput(in TextInputOptions options) =>
        InputSession.Current.BeginText(options);

    /// <summary>Fires when the active control scheme changes.</summary>
    public static event Action<ControlSchemeChanged> SchemeChanged
    {
        add => SchemeChangedDispatcher.Register(value);
        remove => SchemeChangedDispatcher.Unregister(value);
    }

    /// <summary>Programmatically sets the active control scheme.</summary>
    public static void SetScheme(ControlScheme scheme)
    {
        InputGuards.RequireName(scheme.Name, nameof(scheme));
        byte[] bytes = InputGuards.StrictUtf8.GetBytes(scheme.Name);
        unsafe
        {
            fixed (byte* ptr = bytes)
            {
                StatusCode status = NativeMethods.acacia_input_set_scheme(0, (IntPtr)ptr, bytes.Length);
                if (status != StatusCode.Ok)
                    throw new InvalidOperationException(NativeErrors.Describe("Input scheme change failed", status));
            }
        }
    }

    private static unsafe string ReadActiveScheme()
    {
        int len = NativeMethods.acacia_input_active_scheme(0, IntPtr.Zero, 0);
        if (len < 0)
            throw new InvalidOperationException("Input active scheme read failed.");
        if (len == 0)
            return string.Empty;

        byte[] bytes = new byte[len];
        fixed (byte* ptr = bytes)
        {
            int required = NativeMethods.acacia_input_active_scheme(0, (IntPtr)ptr, bytes.Length);
            if (required != bytes.Length)
                throw new InvalidOperationException("Input active scheme read failed.");
        }
        return InputGuards.StrictUtf8.GetString(bytes);
    }

    internal static IReadOnlyList<InputControl> ReadDeviceControls(InputDevice device)
    {
        int count = NativeMethods.acacia_input_device_control_count(device.Id);
        if (count < 0)
            throw new InvalidOperationException($"Input device '{device.Name}' control count read failed.");
        if (count == 0)
            return Array.Empty<InputControl>();

        var controls = new List<InputControl>(count);
        for (int i = 0; i < count; i++)
        {
            string name = ReadDeviceControlString(device.Id, i);
            InputValueKind valueKind =
                ToInputValueKindStrict(NativeMethods.acacia_input_device_control_value_kind(device.Id, i));
            InputControlBindingKind bindingKind =
                ToInputControlBindingKindStrict(NativeMethods.acacia_input_device_control_binding_kind(device.Id, i));
            ulong customTypeId = NativeMethods.acacia_input_device_control_value_type_id(device.Id, i);
            ulong customSchemaHash = NativeMethods.acacia_input_device_control_value_schema_hash(device.Id, i);
            if (valueKind == InputValueKind.Custom)
                InputGuards.RequireCustomSchema(customTypeId, customSchemaHash, nameof(device));
            controls.Add(new InputControl(device, name, valueKind, bindingKind, customTypeId, customSchemaHash));
        }
        return new ReadOnlyCollection<InputControl>(controls);
    }

    internal static unsafe InputValue ReadControlValue(
        string path,
        ulong expectedCustomTypeId = 0UL,
        ulong expectedCustomSchemaHash = 0UL)
    {
        InputGuards.RequireActionPath(path, nameof(path));
        byte[] bytes = InputGuards.StrictUtf8.GetBytes(path);
        ControlValue value;
        fixed (byte* ptr = bytes)
        {
            StatusCode status = NativeMethods.acacia_input_read_control((IntPtr)ptr, bytes.Length, (IntPtr)(&value));
            if (status != StatusCode.Ok)
                throw new InvalidOperationException(NativeErrors.Describe($"Input control '{path}' read failed", status));
        }

        InputGuards.RequireBoolByte(value.CustomActuated, nameof(value));
        ulong customTypeId = value.CustomTypeId != 0UL ? value.CustomTypeId : expectedCustomTypeId;
        ulong customSchemaHash = value.CustomSchemaHash != 0UL
            ? value.CustomSchemaHash
            : expectedCustomSchemaHash;
        if (value.ValueType == 255)
        {
            if (customTypeId == 0UL || customSchemaHash == 0UL)
                throw new InvalidOperationException($"Input control '{path}' custom schema is missing.");

            if (!TryReadControlCustomPayload(path, customTypeId, customSchemaHash, out byte[] payload))
                throw new InvalidOperationException($"Input control '{path}' custom payload read failed.");

            return InputValue.FromNative(
                value.ValueType,
                value.ValueF0,
                value.ValueF1,
                value.ValueF2,
                value.ValueF3,
                value.ValueF4,
                value.ValueF5,
                value.ValueF6,
                customTypeId,
                customSchemaHash,
                payload,
                value.CustomActuated != 0);
        }

        return InputValue.FromNative(
            value.ValueType,
            value.ValueF0,
            value.ValueF1,
            value.ValueF2,
            value.ValueF3,
            value.ValueF4,
            value.ValueF5,
            value.ValueF6);
    }

    private static unsafe bool TryReadControlCustomPayload(
        string path,
        ulong customTypeId,
        ulong customSchemaHash,
        out byte[] payload)
    {
        payload = Array.Empty<byte>();
        byte[] pathBytes = InputGuards.StrictUtf8.GetBytes(path);
        fixed (byte* pathPtr = pathBytes)
        {
            int required = 0;
            StatusCode status = NativeMethods.acacia_input_read_control_custom(
                (IntPtr)pathPtr,
                pathBytes.Length,
                customTypeId,
                customSchemaHash,
                IntPtr.Zero,
                0,
                (IntPtr)(&required));
            if (status != StatusCode.Ok)
                return false;
            if (required < 0)
                return false;
            if (required == 0)
                return true;

            payload = new byte[required];
            fixed (byte* payloadPtr = payload)
            {
                status = NativeMethods.acacia_input_read_control_custom(
                    (IntPtr)pathPtr,
                    pathBytes.Length,
                    customTypeId,
                    customSchemaHash,
                    (IntPtr)payloadPtr,
                    payload.Length,
                    (IntPtr)(&required));
            }
            return status == StatusCode.Ok && required >= 0 && required <= payload.Length;
        }
    }

    private static InputValueKind ToInputValueKind(byte value)
    {
        return value switch
        {
            0 => InputValueKind.None,
            1 => InputValueKind.Button,
            2 => InputValueKind.Axis,
            3 => InputValueKind.Vector2,
            4 => InputValueKind.Vector3,
            5 => InputValueKind.Quaternion,
            6 => InputValueKind.Pose,
            255 => InputValueKind.Custom,
            _ => InputValueKind.None,
        };
    }

    private static InputValueKind ToInputValueKindStrict(byte value)
    {
        var kind = ToInputValueKind(value);
        if (kind == InputValueKind.None && value != 0)
            throw new InvalidOperationException($"Unknown InputValueKind tag {value}.");
        return kind;
    }

    private static InputControlBindingKind ToInputControlBindingKind(byte value)
    {
        return value switch
        {
            1 => InputControlBindingKind.Button,
            2 => InputControlBindingKind.Axis,
            3 => InputControlBindingKind.Vector2,
            _ => InputControlBindingKind.None,
        };
    }

    private static InputControlBindingKind ToInputControlBindingKindStrict(byte value)
    {
        var kind = ToInputControlBindingKind(value);
        if (kind == InputControlBindingKind.None && value != 0)
            throw new InvalidOperationException($"Unknown InputControlBindingKind tag {value}.");
        return kind;
    }

    private static unsafe string ReadDeviceString(uint deviceId, Func<uint, IntPtr, int, int> read)
    {
        int length = read(deviceId, IntPtr.Zero, 0);
        if (length < 0)
            throw new InvalidOperationException("Input device string read failed.");
        if (length == 0)
            return string.Empty;

        byte[] buffer = new byte[length];
        fixed (byte* ptr = buffer)
        {
            int required = read(deviceId, (IntPtr)ptr, buffer.Length);
            if (required != buffer.Length)
                throw new InvalidOperationException("Input device string read failed.");
        }
        return InputGuards.StrictUtf8.GetString(buffer);
    }

    private static unsafe string ReadDeviceControlString(uint deviceId, int controlIndex)
    {
        int length = NativeMethods.acacia_input_device_control_name(deviceId, controlIndex, IntPtr.Zero, 0);
        if (length < 0)
            throw new InvalidOperationException("Input device control name read failed.");
        if (length == 0)
            return string.Empty;

        byte[] buffer = new byte[length];
        fixed (byte* ptr = buffer)
        {
            int required = NativeMethods.acacia_input_device_control_name(deviceId, controlIndex, (IntPtr)ptr, buffer.Length);
            if (required != buffer.Length)
                throw new InvalidOperationException("Input device control name read failed.");
        }
        return InputGuards.StrictUtf8.GetString(buffer);
    }
}
