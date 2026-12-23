using System.Numerics;

namespace Acacia.Engine.Input;

/// <summary>One gyroscope's reading in the latest frame.</summary>
public readonly struct GyroscopeDevice
{
    private GyroscopeDevice(InputDevice device) => Device = device;

    public InputDevice Device { get; }

    /// <summary>The gyroscope <paramref name="device"/> is, when its layout is or extends <c>Gyroscope</c>.</summary>
    public static bool TryOf(InputDevice device, out GyroscopeDevice gyroscope)
    {
        bool valid = device.Is(InputLayouts.Gyroscope);
        gyroscope = valid ? new(device) : default;
        return valid;
    }

    public bool IsConnected => Device.IsConnected;
    public string Name => Device.Name;

    /// <summary>How fast the device turns about each axis, in radians per second.</summary>
    public Vector3 AngularVelocity =>
        InputControlPath.TryParse("Gyroscope/AngularVelocity", out var path)
        && Input.ReadDeviceControlValue(Device, path).TryGetVector3(out var value)
            ? value
            : Vector3.Zero;
}
