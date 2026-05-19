using System.Collections.ObjectModel;
using System.Text;

namespace Acacia.Engine;

/// <summary>Provides the action-first input API used by generated action maps.</summary>
public static class Input
{
    private static readonly Dictionary<string, ActionCacheEntry> _actionCache = new();

    /// <summary>The current input frame number.</summary>
    public static ulong FrameNumber => NativeMethods.acacia_input_get_frame_number();

    /// <summary>The timestamp of the current input frame.</summary>
    public static TimeSpan FrameTime =>
        TimeSpan.FromSeconds(NativeMethods.acacia_input_get_frame_timestamp());

    /// <summary>The currently active control scheme.</summary>
    public static ControlScheme ActiveScheme => new(ReadActiveScheme());

    /// <summary>Current devices reported by registered native input providers.</summary>
    public static IReadOnlyList<InputDevice> Devices
    {
        get
        {
            int count = NativeMethods.acacia_input_device_count();
            if (count <= 0)
                return Array.Empty<InputDevice>();

            var devices = new List<InputDevice>(count);
            for (int i = 0; i < count; i++)
            {
                uint id = NativeMethods.acacia_input_device_id(i);
                if (id == uint.MaxValue)
                    continue;

                string type = ReadDeviceString(id, NativeMethods.acacia_input_device_type);
                string name = ReadDeviceString(id, NativeMethods.acacia_input_device_name);
                devices.Add(new InputDevice(id, type, name));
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
        byte[] nameBytes = Encoding.UTF8.GetBytes(options.Name);
        string mapsJoined = string.Join(",", options.Maps.Select(map => map.Name));
        byte[] mapsBytes = Encoding.UTF8.GetBytes(mapsJoined);

        unsafe
        {
            fixed (byte* namePtr = nameBytes)
            fixed (byte* mapsPtr = mapsBytes)
            {
                uint id = NativeMethods.acacia_input_push_context(
                    (IntPtr)namePtr, nameBytes.Length,
                    options.Priority,
                    (IntPtr)mapsPtr, mapsBytes.Length,
                    options.ConsumeAll ? (byte)1 : (byte)0,
                    options.Modal ? (byte)1 : (byte)0);
                return new InputContext(id);
            }
        }
    }

    /// <summary>Programmatically sets the active control scheme.</summary>
    public static void SetScheme(ControlScheme scheme)
    {
        byte[] bytes = Encoding.UTF8.GetBytes(scheme.Name);
        unsafe
        {
            fixed (byte* ptr = bytes)
            {
                NativeMethods.acacia_input_set_scheme((IntPtr)ptr, bytes.Length);
            }
        }
    }

    /// <summary>Resolves an action path into an action handle. Intended for generated action code.</summary>
    public static InputAction ResolveAction(string path, InputValueKind valueKind) =>
        new(path, valueKind);

    /// <summary>Resolves an action path into a typed action handle. Intended for generated action code.</summary>
    public static InputAction<T> ResolveAction<T>(string path, InputValueType<T> valueType) =>
        new(new InputAction(path, valueType.Kind, valueType.TypeId, valueType.SchemaHash), valueType);

    internal static unsafe ulong FindActionCached(
        string path,
        InputValueKind expectedKind,
        ulong expectedTypeId,
        ulong expectedSchemaHash)
    {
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
            ulong actualTypeId = NativeMethods.acacia_input_action_value_type_id(id);
            ulong actualSchemaHash = NativeMethods.acacia_input_action_value_schema_hash(id);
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

    private static unsafe ulong FindAction(string path)
    {
        byte[] bytes = Encoding.UTF8.GetBytes(path);
        fixed (byte* ptr = bytes)
        {
            return NativeMethods.acacia_input_find_action((IntPtr)ptr, bytes.Length);
        }
    }

    private static unsafe string ReadActiveScheme()
    {
        byte* buf = stackalloc byte[256];
        int len = NativeMethods.acacia_input_active_scheme((IntPtr)buf, 256);
        return len <= 0 ? string.Empty : Encoding.UTF8.GetString(buf, len);
    }

    private static InputValueKind ReadActionValueKind(ulong actionId)
    {
        byte value = NativeMethods.acacia_input_action_value_kind(actionId);
        return ToInputValueKind(value);
    }

    internal static IReadOnlyList<InputControl> ReadDeviceControls(InputDevice device)
    {
        int count = NativeMethods.acacia_input_device_control_count(device.Id);
        if (count <= 0)
            return Array.Empty<InputControl>();

        var controls = new List<InputControl>(count);
        for (int i = 0; i < count; i++)
        {
            string name = ReadDeviceControlString(device.Id, i);
            InputValueKind valueKind =
                ToInputValueKind(NativeMethods.acacia_input_device_control_value_kind(device.Id, i));
            InputControlBindingKind bindingKind =
                ToInputControlBindingKind(NativeMethods.acacia_input_device_control_binding_kind(device.Id, i));
            ulong customTypeId = NativeMethods.acacia_input_device_control_value_type_id(device.Id, i);
            ulong customSchemaHash = NativeMethods.acacia_input_device_control_value_schema_hash(device.Id, i);
            controls.Add(new InputControl(device, name, valueKind, bindingKind, customTypeId, customSchemaHash));
        }
        return new ReadOnlyCollection<InputControl>(controls);
    }

    internal static unsafe InputValue ReadControlValue(
        string path,
        ulong expectedCustomTypeId = 0UL,
        ulong expectedCustomSchemaHash = 0UL)
    {
        byte[] bytes = Encoding.UTF8.GetBytes(path);
        ControlValue value;
        fixed (byte* ptr = bytes)
        {
            StatusCode status = NativeMethods.acacia_input_read_control((IntPtr)ptr, bytes.Length, (IntPtr)(&value));
            if (status != StatusCode.Ok)
                return InputValue.None;
        }

        ulong customTypeId = value.CustomTypeId != 0UL ? value.CustomTypeId : expectedCustomTypeId;
        ulong customSchemaHash = value.CustomSchemaHash != 0UL
            ? value.CustomSchemaHash
            : expectedCustomSchemaHash;
        if (value.ValueType == 255 && customTypeId != 0UL && customSchemaHash != 0UL)
        {
            if (!TryReadControlCustomPayload(path, customTypeId, customSchemaHash, out byte[] payload))
                return InputValue.None;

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
        byte[] pathBytes = Encoding.UTF8.GetBytes(path);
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
            return status == StatusCode.Ok;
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

    private static unsafe string ReadDeviceString(uint deviceId, Func<uint, IntPtr, int, int> read)
    {
        int length = read(deviceId, IntPtr.Zero, 0);
        if (length <= 0)
            return string.Empty;

        byte[] buffer = new byte[length];
        fixed (byte* ptr = buffer)
        {
            read(deviceId, (IntPtr)ptr, buffer.Length);
        }
        return Encoding.UTF8.GetString(buffer);
    }

    private static unsafe string ReadDeviceControlString(uint deviceId, int controlIndex)
    {
        int length = NativeMethods.acacia_input_device_control_name(deviceId, controlIndex, IntPtr.Zero, 0);
        if (length <= 0)
            return string.Empty;

        byte[] buffer = new byte[length];
        fixed (byte* ptr = buffer)
        {
            NativeMethods.acacia_input_device_control_name(deviceId, controlIndex, (IntPtr)ptr, buffer.Length);
        }
        return Encoding.UTF8.GetString(buffer);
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
        if (expectedKind == InputValueKind.None || actualKind == InputValueKind.None || expectedKind == actualKind)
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
