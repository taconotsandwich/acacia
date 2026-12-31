using System.Collections.ObjectModel;
using System.Numerics;

namespace Acacia.Engine.Input;

/// <summary>Provides the action-first input API used by generated action maps.</summary>
public static partial class Input
{
    /// <summary>
    /// Lists action event handlers by user, action and event, preserving the
    /// dispatch order within each event. Disabled owners remain listed.
    /// </summary>
    internal static IReadOnlyList<InputHandlerInfo> GetHandlers() => InputSession.Current.Handlers.Snapshot();

    /// <summary>The current input frame number.</summary>
    public static ulong FrameNumber => NativeMethods.acacia_input_get_frame_number();

    /// <summary>The elapsed time in the current input frame.</summary>
    public static TimeSpan FrameTime
    {
        get
        {
            double seconds = NativeMethods.acacia_input_get_frame_delta();
            RuntimeReferenceGuards.RequireFinite(seconds, nameof(FrameTime));
            if (seconds < 0.0)
                throw new InvalidOperationException("Input frame delta must be non-negative.");
            return TimeSpan.FromSeconds(seconds);
        }
    }

    /// <summary>The primary local user. It always exists.</summary>
    public static InputUser PrimaryUser => new(0);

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

                devices.Add(ReadDevice(id));
            }
            return new ReadOnlyCollection<InputDevice>(devices);
        }
    }

    /// <summary>
    /// Begins taking text: the main window's input method stays on until the
    /// session is disposed or the running scripts end. While a UI field has
    /// focus, the field's caret places the candidates. Where no physical
    /// keyboard types, an on-screen keyboard shows for the session: the
    /// platform's own on a phone or tablet, and the engine UI's while the
    /// player drives the game with a controller, which composes its draft and
    /// commits it on Done.
    /// </summary>
    public static TextInputSession BeginTextInput(in TextInputOptions options) =>
        InputSession.Current.BeginText(options);

    /// <summary>
    /// Copies pan gestures recognized on <paramref name="windowId"/> (<c>0</c> = primary window)
    /// during the latest frame into <paramref name="destination"/>, returning the total available count.
    /// At most <c>destination.Length</c> entries are written.
    /// </summary>
    public static unsafe int ReadPanGestures(Span<PanGesture> destination, ulong windowId = 0)
    {
        if (destination.IsEmpty)
        {
            int available = NativeMethods.acacia_input_read_pan_gestures(windowId, IntPtr.Zero, 0);
            if (available < 0)
                throw new InvalidOperationException(NativeErrors.Describe("Input pan gesture count read failed"));
            return available;
        }

        const int StackLimit = 32;
        FfiPanGesture[]? rented = null;
        Span<FfiPanGesture> raw =
            destination.Length <= StackLimit
                ? stackalloc FfiPanGesture[destination.Length]
                : (rented = new FfiPanGesture[destination.Length]);
        int count;
        fixed (FfiPanGesture* ptr = raw)
        {
            count = NativeMethods.acacia_input_read_pan_gestures(windowId, (IntPtr)ptr, raw.Length);
        }
        if (count < 0)
            throw new InvalidOperationException(NativeErrors.Describe("Input pan gesture read failed"));
        int written = Math.Min(count, destination.Length);
        for (int i = 0; i < written; i++)
        {
            ref readonly FfiPanGesture entry = ref raw[i];
            InputGuards.RequireGesturePhase(entry.Phase, nameof(destination));
            destination[i] = new PanGesture(
                entry.Phase,
                entry.Pointer,
                new Vector2(entry.PositionX, entry.PositionY),
                new Vector2(entry.DeltaX, entry.DeltaY)
            );
        }
        _ = rented;
        return count;
    }

    /// <summary>
    /// Copies pinch gestures recognized on <paramref name="windowId"/> (<c>0</c> = primary window)
    /// during the latest frame into <paramref name="destination"/>, returning the total available count.
    /// At most <c>destination.Length</c> entries are written.
    /// </summary>
    public static unsafe int ReadPinchGestures(Span<PinchGesture> destination, ulong windowId = 0)
    {
        if (destination.IsEmpty)
        {
            int available = NativeMethods.acacia_input_read_pinch_gestures(windowId, IntPtr.Zero, 0);
            if (available < 0)
                throw new InvalidOperationException(NativeErrors.Describe("Input pinch gesture count read failed"));
            return available;
        }

        const int StackLimit = 32;
        FfiPinchGesture[]? rented = null;
        Span<FfiPinchGesture> raw =
            destination.Length <= StackLimit
                ? stackalloc FfiPinchGesture[destination.Length]
                : (rented = new FfiPinchGesture[destination.Length]);
        int count;
        fixed (FfiPinchGesture* ptr = raw)
        {
            count = NativeMethods.acacia_input_read_pinch_gestures(windowId, (IntPtr)ptr, raw.Length);
        }
        if (count < 0)
            throw new InvalidOperationException(NativeErrors.Describe("Input pinch gesture read failed"));
        int written = Math.Min(count, destination.Length);
        for (int i = 0; i < written; i++)
        {
            ref readonly FfiPinchGesture entry = ref raw[i];
            InputGuards.RequireGesturePhase(entry.Phase, nameof(destination));
            destination[i] = new PinchGesture(
                entry.Phase,
                entry.FirstPointer,
                entry.SecondPointer,
                new Vector2(entry.CenterX, entry.CenterY),
                entry.Scale,
                entry.RotationRadians
            );
        }
        _ = rented;
        return count;
    }

    internal static IReadOnlyList<InputControl> ReadDeviceControls(InputDevice device)
    {
        int count = NativeMethods.acacia_input_device_control_count(device.Id.Value);
        if (count < 0)
            throw new InvalidOperationException($"Input device '{device.Name}' control count read failed.");
        if (count == 0)
            return Array.Empty<InputControl>();

        var controls = new List<InputControl>(count);
        for (int i = 0; i < count; i++)
        {
            var path = new InputControlPath(NativeMethods.acacia_input_device_control_path(device.Id.Value, i));
            InputValueKind valueKind = ToInputValueKindStrict(
                NativeMethods.acacia_input_device_control_value_kind(device.Id.Value, i)
            );
            InputControlBindingKind bindingKind = ToInputControlBindingKindStrict(
                NativeMethods.acacia_input_device_control_binding_kind(device.Id.Value, i)
            );
            ulong customTypeId = NativeMethods.acacia_input_device_control_value_type_id(device.Id.Value, i);
            ulong customSchemaHash = NativeMethods.acacia_input_device_control_value_schema_hash(device.Id.Value, i);
            if (valueKind == InputValueKind.Custom)
                InputGuards.RequireCustomSchema(customTypeId, customSchemaHash, nameof(device));
            controls.Add(new InputControl(device, path, valueKind, bindingKind, customTypeId, customSchemaHash));
        }
        return new ReadOnlyCollection<InputControl>(controls);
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

    internal static unsafe string ReadNativeString<T>(T deviceId, Func<T, IntPtr, int, int> read)
    {
        int length = read(deviceId, IntPtr.Zero, 0);
        if (length < 0)
            throw new InvalidOperationException("Input string read failed.");
        if (length == 0)
            return string.Empty;

        byte[] buffer = new byte[length];
        fixed (byte* ptr = buffer)
        {
            int required = read(deviceId, (IntPtr)ptr, buffer.Length);
            if (required != buffer.Length)
                throw new InvalidOperationException("Input string read failed.");
        }
        return RuntimeReferenceGuards.StrictUtf8.GetString(buffer);
    }

    internal static InputDevice ReadDevice(uint id) =>
        new(
            id,
            new InputDeviceLayout(NativeMethods.acacia_input_device_layout(id)),
            ReadNativeString(id, NativeMethods.acacia_input_device_name),
            new PlatformUserId(NativeMethods.acacia_input_device_platform_user(id))
        );

    internal static InputDevice FirstDevice(InputDeviceLayout layout)
    {
        foreach (var device in Devices)
            if (device.Is(layout))
                return device;
        return default;
    }

    internal static unsafe InputValue ReadDeviceControlValue(InputDevice device, InputControlPath path)
    {
        if (!device.Layout.IsValid || path.IsNone)
            return InputValue.None;
        ControlValue value;
        StatusCode status = NativeMethods.acacia_input_read_device_control(device.Id.Value, path.Id, (IntPtr)(&value));
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe("Input control read failed", status));
        return InputValue.FromNative(
            value.ValueType,
            value.ValueF0,
            value.ValueF1,
            value.ValueF2,
            value.ValueF3,
            value.ValueF4,
            value.ValueF5,
            value.ValueF6
        );
    }

    internal static bool ReadDeviceControlEdge(InputDevice device, InputControlPath path, bool started) =>
        device.Layout.IsValid
        && !path.IsNone
        && NativeMethods.acacia_input_device_control_edge(device.Id.Value, path.Id, started ? (byte)1 : (byte)0) != 0;

    public static unsafe IReadOnlyList<InputUser> Users
    {
        get
        {
            int count = NativeMethods.acacia_input_user_indices(IntPtr.Zero, 0);
            if (count <= 0)
                return Array.Empty<InputUser>();
            int[] indices = new int[count];
            fixed (int* ptr = indices)
            {
                if (NativeMethods.acacia_input_user_indices((IntPtr)ptr, count) != count)
                    throw new InvalidOperationException("Input users changed while reading.");
            }
            return Array.AsReadOnly(Array.ConvertAll(indices, index => new InputUser(index)));
        }
    }

    /// <summary>
    /// Whether rumble reaches any device, for every user: the game's rumble setting. Off, every
    /// motor, motor curve, trigger motor and trigger effect call still checks its arguments but
    /// reaches no device, and turning it off stops what plays. On until a script turns it off;
    /// play's end turns it on again.
    /// </summary>
    public static unsafe bool RumbleEnabled
    {
        get
        {
            byte enabled = 0;
            RequireRumbleSetting(NativeMethods.acacia_input_rumble_get_enabled((IntPtr)(&enabled)));
            return enabled != 0;
        }
        set => RequireRumbleSetting(NativeMethods.acacia_input_rumble_set_enabled(value ? (byte)1 : (byte)0));
    }

    /// <summary>
    /// The fraction, 0 to 1, that every user's motor, motor curve, trigger motor and trigger effect
    /// strengths are multiplied by: later calls, and the playing motor curves' next samples. 1 until
    /// set; play's end restores it.
    /// </summary>
    /// <exception cref="ArgumentOutOfRangeException">The value is not between 0 and 1.</exception>
    public static unsafe float RumbleStrength
    {
        get
        {
            float strength = 0;
            RequireRumbleSetting(NativeMethods.acacia_input_rumble_get_strength((IntPtr)(&strength)));
            return strength;
        }
        set
        {
            if (!float.IsFinite(value) || value is < 0 or > 1)
                throw new ArgumentOutOfRangeException(nameof(value));
            RequireRumbleSetting(NativeMethods.acacia_input_rumble_set_strength(value));
        }
    }

    private static void RequireRumbleSetting(StatusCode status)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe("Input rumble setting failed", status));
    }

    /// <summary>
    /// Whether motion sensors (gyroscope, accelerometer and attitude sensor) have been requested.
    /// Off by default on every platform. Enabling is a request that never fails: on a platform
    /// without sensors permission reads <see cref="MotionSensorPermission.Denied"/>; on the web,
    /// enabling outside a user gesture leaves permission <see cref="MotionSensorPermission.Pending"/>
    /// until the next gesture. Disabling stops platform sensor listeners and disconnects the sensor
    /// devices.
    /// </summary>
    public static unsafe bool MotionSensorsEnabled
    {
        get
        {
            byte enabled = 0;
            StatusCode status = NativeMethods.acacia_input_motion_sensors_get_enabled((IntPtr)(&enabled));
            if (status != StatusCode.Ok)
                throw new InvalidOperationException(NativeErrors.Describe("Input motion sensors read failed", status));
            return enabled != 0;
        }
        set
        {
            StatusCode status = NativeMethods.acacia_input_motion_sensors_set_enabled(value ? (byte)1 : (byte)0);
            if (status != StatusCode.Ok)
                throw new InvalidOperationException(NativeErrors.Describe("Input motion sensors write failed", status));
        }
    }

    /// <summary>Whether the app may read the device's motion sensors.</summary>
    public static unsafe MotionSensorPermission MotionSensorPermission
    {
        get
        {
            byte permission = 0;
            StatusCode status = NativeMethods.acacia_input_motion_sensor_permission((IntPtr)(&permission));
            if (status != StatusCode.Ok)
                throw new InvalidOperationException(
                    NativeErrors.Describe("Input motion sensor permission read failed", status)
                );
            if (permission > (byte)MotionSensorPermission.Denied)
                throw new InvalidOperationException(
                    $"Input motion sensor permission read returned unknown value {permission}."
                );
            return (MotionSensorPermission)permission;
        }
    }

    public static InputUser AddUser()
    {
        int index = NativeMethods.acacia_input_add_user();
        if (index < 0)
            throw new InvalidOperationException(NativeErrors.Describe("Input user creation failed"));
        return new InputUser(index);
    }

    public static void RemoveUser(InputUser user)
    {
        StatusCode status = NativeMethods.acacia_input_remove_user(user.Index);
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe("Input user removal failed", status));
    }

    public static event InputDeviceChangedHandler DeviceChanged
    {
        add => InputEventSubscription.Add(-1, InputHandlerEvent.DeviceChanged, value);
        remove => InputEventSubscription.Remove(-1, InputHandlerEvent.DeviceChanged, value);
    }

    public static event InputUnpairedDeviceHandler UnpairedDeviceUsed
    {
        add => InputEventSubscription.Add(-1, InputHandlerEvent.UnpairedDeviceUsed, value);
        remove => InputEventSubscription.Remove(-1, InputHandlerEvent.UnpairedDeviceUsed, value);
    }
}
