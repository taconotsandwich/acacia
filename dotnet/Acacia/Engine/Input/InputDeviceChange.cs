namespace Acacia.Engine.Input;

public readonly record struct InputDeviceChange(InputDevice Device, InputDeviceChangeKind Kind);
