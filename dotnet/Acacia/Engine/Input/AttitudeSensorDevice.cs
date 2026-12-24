using System.Numerics;

namespace Acacia.Engine.Input;

/// <summary>One attitude sensor's reading in the latest frame.</summary>
public readonly struct AttitudeSensorDevice
{
    private AttitudeSensorDevice(InputDevice device) => Device = device;

    public InputDevice Device { get; }

    /// <summary>
    /// The attitude sensor <paramref name="device"/> is, when its layout is or extends <c>AttitudeSensor</c>.
    /// </summary>
    public static bool TryOf(InputDevice device, out AttitudeSensorDevice sensor)
    {
        bool valid = device.Is(InputLayouts.AttitudeSensor);
        sensor = valid ? new(device) : default;
        return valid;
    }

    public bool IsConnected => Device.IsConnected;
    public string Name => Device.Name;

    /// <summary>The device's orientation in space.</summary>
    public Quaternion Attitude =>
        InputControlPath.TryParse("AttitudeSensor/Attitude", out var path)
        && Input.ReadDeviceControlValue(Device, path).TryGetQuaternion(out var value)
            ? value
            : Quaternion.Identity;
}
