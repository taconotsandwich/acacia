using System.Numerics;

namespace Acacia.Engine.Input;

/// <summary>One accelerometer's reading in the latest frame.</summary>
public readonly struct AccelerometerDevice
{
    private AccelerometerDevice(InputDevice device) => Device = device;

    public InputDevice Device { get; }

    /// <summary>
    /// The accelerometer <paramref name="device"/> is, when its layout is or extends <c>Accelerometer</c>.
    /// </summary>
    public static bool TryOf(InputDevice device, out AccelerometerDevice accelerometer)
    {
        bool valid = device.Is(InputLayouts.Accelerometer);
        accelerometer = valid ? new(device) : default;
        return valid;
    }

    public bool IsConnected => Device.IsConnected;
    public string Name => Device.Name;

    /// <summary>
    /// The device's acceleration along each axis, gravity included, in metres per second squared,
    /// using the reaction-to-gravity convention (+9.81 along the upward axis at rest, matching Android).
    /// </summary>
    public Vector3 Acceleration =>
        InputControlPath.TryParse("Accelerometer/Acceleration", out var path)
        && Input.ReadDeviceControlValue(Device, path).TryGetVector3(out var value)
            ? value
            : Vector3.Zero;
}
