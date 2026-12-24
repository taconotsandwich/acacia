using System.Numerics;

namespace Acacia.Engine.Input;

/// <summary>One pen's controls in the latest frame.</summary>
public readonly struct PenDevice
{
    private PenDevice(InputDevice device) => Device = device;

    public InputDevice Device { get; }

    /// <summary>The pen <paramref name="device"/> is, when its layout is or extends <c>Pen</c>.</summary>
    public static bool TryOf(InputDevice device, out PenDevice pen)
    {
        bool valid = device.Is(InputLayouts.Pen);
        pen = valid ? new(device) : default;
        return valid;
    }

    public bool IsConnected => Device.IsConnected;
    public string Name => Device.Name;

    /// <summary>Whether <paramref name="button"/> went down this frame.</summary>
    public bool StartedThisFrame(PenButton button) =>
        Input.ReadDeviceControlEdge(Device, InputControlPath.Of(button), true);

    /// <summary>Whether <paramref name="button"/> went up this frame.</summary>
    public bool CanceledThisFrame(PenButton button) =>
        Input.ReadDeviceControlEdge(Device, InputControlPath.Of(button), false);

    /// <summary>Whether <paramref name="button"/> is down; the tip is down while it touches the surface.</summary>
    public bool IsPressed(PenButton button) =>
        Input.ReadDeviceControlValue(Device, InputControlPath.Of(button)).IsActuated;

    /// <summary>Whether the pen is in range above the surface without touching it.</summary>
    public bool IsHovering => Input.ReadDeviceControlValue(Device, Path("Hover")).IsActuated;

    /// <summary>Where the pen points, in the primary window's physical pixels.</summary>
    public Vector2 Position => Vector("Position");

    /// <summary>How hard the tip presses, 0 to 1.</summary>
    public float Pressure => Axis("Pressure");

    /// <summary>How far the pen leans along each axis, -1 to 1.</summary>
    public Vector2 Tilt => Vector("Tilt");

    /// <summary>How far the pen has turned about its own axis, 0 to 1 of a full turn.</summary>
    public float Twist => Axis("Twist");

    private float Axis(string control) =>
        Input.ReadDeviceControlValue(Device, Path(control)).TryGetAxis(out float value) ? value : 0;

    private Vector2 Vector(string control) =>
        Input.ReadDeviceControlValue(Device, Path(control)).TryGetVector2(out var value) ? value : Vector2.Zero;

    private static InputControlPath Path(string control) =>
        InputControlPath.TryParse("Pen/" + control, out var path) ? path : InputControlPath.None;
}
