namespace Acacia.Engine;

public static partial class Input
{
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
}
