using System.Collections.ObjectModel;
namespace Acacia.Engine;

/// <summary>Provides the action-first input API used by generated action maps.</summary>
public static class Input
{
    private static readonly Dictionary<string, ActionCacheEntry> _actionCache = new();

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

    /// <summary>The currently active control scheme.</summary>
    public static ControlScheme ActiveScheme => new(ReadActiveScheme());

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

    /// <summary>Fires when the active control scheme changes.</summary>
    public static event Action<ControlSchemeChanged> SchemeChanged
    {
        add => SchemeChangedDispatcher.Register(value);
        remove => SchemeChangedDispatcher.Unregister(value);
    }

    /// <summary>Pushes a context onto the priority-ordered input context stack.</summary>
    public static InputContext PushContext(InputContextOptions options)
    {
        ValidateContextOptions(options);
        byte[] nameBytes = InputGuards.StrictUtf8.GetBytes(options.Name);
        byte[] mapBytes = InputGuards.StrictUtf8.GetBytes(options.Map.Name);

        unsafe
        {
            fixed (byte* namePtr = nameBytes)
            fixed (byte* mapPtr = mapBytes)
            {
                uint id = NativeMethods.acacia_input_push_context(
                    0, (IntPtr)namePtr, nameBytes.Length,
                    options.Priority,
                    (IntPtr)mapPtr, mapBytes.Length,
                    (byte)options.Blocking);
                if (id == uint.MaxValue)
                    throw new InvalidOperationException(NativeErrors.Describe("Input context push failed"));
                return new InputContext(0, id);
            }
        }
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

    /// <summary>Resolves an action path into an action handle. Intended for generated action code.</summary>
    public static InputAction ResolveAction(string path, InputValueKind valueKind) =>
        new(path, valueKind);

    /// <summary>Resolves an action path into a typed action handle. Intended for generated action code.</summary>
    public static InputAction<T> ResolveAction<T>(string path, InputValueType<T> valueType)
    {
        valueType.Validate(nameof(valueType));
        return new(new InputAction(path, valueType.Kind, valueType.TypeId, valueType.SchemaHash), valueType);
    }

    internal static unsafe ulong FindActionCached(
        string path,
        InputValueKind expectedKind,
        ulong expectedTypeId,
        ulong expectedSchemaHash)
    {
        InputGuards.RequireActionPath(path, nameof(path));
        InputGuards.RequireValueKind(expectedKind, nameof(expectedKind));
        if (_actionCache.TryGetValue(path, out ActionCacheEntry cached))
        {
            ValidateActionType(
                path,
                expectedKind,
                expectedTypeId,
                expectedSchemaHash,
                cached.ValueKind,
                cached.TypeId,
                cached.SchemaHash);
            return cached.Id;
        }

        ulong id = FindAction(path);
        if (id != 0)
        {
            InputValueKind actualKind = ReadActionValueKind(id);
            ulong actualTypeId = NativeMethods.acacia_input_action_value_type_id(0, id);
            ulong actualSchemaHash = NativeMethods.acacia_input_action_value_schema_hash(0, id);
            ValidateActionType(
                path,
                expectedKind,
                expectedTypeId,
                expectedSchemaHash,
                actualKind,
                actualTypeId,
                actualSchemaHash);
            _actionCache[path] = new ActionCacheEntry(id, actualKind, actualTypeId, actualSchemaHash);
        }
        return id;
    }

    internal static void ResetForPlayExit() => _actionCache.Clear();

    internal static void CacheActionForTests(
        string path,
        ulong id,
        InputValueKind valueKind,
        ulong typeId,
        ulong schemaHash)
    {
        _actionCache[path] = new ActionCacheEntry(id, valueKind, typeId, schemaHash);
    }

    internal static int CachedActionCountForTests => _actionCache.Count;

    private static unsafe ulong FindAction(string path)
    {
        InputGuards.RequireActionPath(path, nameof(path));
        byte[] bytes = InputGuards.StrictUtf8.GetBytes(path);
        fixed (byte* ptr = bytes)
        {
            return NativeMethods.acacia_input_find_action(0, (IntPtr)ptr, bytes.Length);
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

    private static InputValueKind ReadActionValueKind(ulong actionId)
    {
        byte value = NativeMethods.acacia_input_action_value_kind(0, actionId);
        return ToInputValueKindStrict(value);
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

    private static void ValidateContextOptions(InputContextOptions options)
    {
        InputGuards.RequireName(options.Name, nameof(options));
        InputGuards.RequireName(options.Map.Name, nameof(options));
        if (!Enum.IsDefined(options.Blocking))
            throw new ArgumentOutOfRangeException(nameof(options), options.Blocking, "Invalid input blocking mode.");
    }

    private static void ValidateActionType(
        string path,
        InputValueKind expectedKind,
        ulong expectedTypeId,
        ulong expectedSchemaHash,
        InputValueKind actualKind,
        ulong actualTypeId,
        ulong actualSchemaHash)
    {
        if (expectedKind == InputValueKind.None)
            return;

        if (actualKind == InputValueKind.None)
            throw new InvalidOperationException(
                $"Input action '{path}' has no declared value kind, but managed code requested {expectedKind}.");

        if (expectedKind == actualKind)
        {
            if (expectedKind == InputValueKind.Custom &&
                expectedTypeId != 0UL &&
                expectedTypeId != actualTypeId)
            {
                throw new InvalidOperationException(
                    $"Input action '{path}' has custom value type id {actualTypeId}, but managed code requested {expectedTypeId}.");
            }
            if (expectedKind == InputValueKind.Custom &&
                expectedSchemaHash != 0UL &&
                expectedSchemaHash != actualSchemaHash)
            {
                throw new InvalidOperationException(
                    $"Input action '{path}' has custom schema hash {actualSchemaHash}, but managed code requested {expectedSchemaHash}.");
            }
            return;
        }

        throw new InvalidOperationException(
            $"Input action '{path}' is declared as {actualKind}, but managed code requested {expectedKind}.");
    }

    private readonly record struct ActionCacheEntry(
        ulong Id,
        InputValueKind ValueKind,
        ulong TypeId,
        ulong SchemaHash);
}
