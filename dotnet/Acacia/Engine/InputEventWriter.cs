using System.Numerics;
using Acacia.Engine.Input;

namespace Acacia.Engine;

internal sealed class InputEventWriter
{
    private readonly InputProviderContext _context;

    internal InputEventWriter(InputProviderContext context) => _context = context;

    public void Write(InputDevice device, InputControlPath control, bool pressed) =>
        Write(device, control, InputValue.FromButton(pressed));

    public void Write(InputDevice device, InputControlPath control, float value) =>
        Write(device, control, InputValue.FromAxis(value));

    public void Write(InputDevice device, InputControlPath control, Vector2 value) =>
        Write(device, control, InputValue.FromVector2(value));

    public void Write(InputDevice device, InputControlPath control, InputValue value) =>
        _context.Queue(device, control, value);

    public void WriteAction(InputUser user, InputAction<InputValue> action, InputValue value) =>
        _context.QueueAction(user, action, value);

    internal static ControlValue NativeValue(InputValue value)
    {
        ControlValue native = new() { ValueType = (byte)value.Kind };
        switch (value.Kind)
        {
            case InputValueKind.Button:
                native.ValueF0 = value.Button ? 1 : 0;
                break;
            case InputValueKind.Axis:
                native.ValueF0 = value.Axis;
                break;
            case InputValueKind.Vector2:
                var v2 = value.Vector2;
                native.ValueF0 = v2.X;
                native.ValueF1 = v2.Y;
                break;
            case InputValueKind.Vector3:
                var v3 = value.Vector3;
                native.ValueF0 = v3.X;
                native.ValueF1 = v3.Y;
                native.ValueF2 = v3.Z;
                break;
            case InputValueKind.Quaternion:
                var q = value.Quaternion;
                native.ValueF0 = q.X;
                native.ValueF1 = q.Y;
                native.ValueF2 = q.Z;
                native.ValueF3 = q.W;
                break;
            case InputValueKind.Pose:
                var p = value.Pose;
                native.ValueF0 = p.Position.X;
                native.ValueF1 = p.Position.Y;
                native.ValueF2 = p.Position.Z;
                native.ValueF3 = p.Rotation.X;
                native.ValueF4 = p.Rotation.Y;
                native.ValueF5 = p.Rotation.Z;
                native.ValueF6 = p.Rotation.W;
                break;
            case InputValueKind.Custom:
                native.CustomTypeId = value.CustomTypeId;
                native.CustomSchemaHash = value.CustomSchemaHash;
                native.ValueF0 = value.Axis;
                native.CustomActuated = value.IsActuated ? (byte)1 : (byte)0;
                value.TryGetCustom(value.CustomTypeId, value.CustomSchemaHash, out var payload);
                native.PayloadLen = payload.Length;
                break;
            default:
                throw new ArgumentException("The value is not a declared device control type.", nameof(value));
        }
        return native;
    }
}
