using System.ComponentModel;
using System.Numerics;
using Acacia.Engine.Input;

namespace Acacia.Engine.CompilerServices;

/// <summary>
/// Built-in input value schemas. Editor-generated schemas are emitted under generated action classes.
/// </summary>
[EditorBrowsable(EditorBrowsableState.Never)]
[NoRustTwin("Generated or woven code calls this; Rust has no generator or weaver.")]
public static partial class InputTypes
{
    public static InputValueType<InputValue> Value { get; } =
        InputValueType<InputValue>.BuiltIn(InputValueKind.None, nameof(Value), ReadValue);

    public static InputValueType<bool> Button { get; } =
        InputValueType<bool>.BuiltIn(InputValueKind.Button, nameof(Button), ReadButton);

    public static InputValueType<float> Axis { get; } =
        InputValueType<float>.BuiltIn(InputValueKind.Axis, nameof(Axis), ReadAxis);

    public static InputValueType<Vector2> Vector2 { get; } =
        InputValueType<Vector2>.BuiltIn(InputValueKind.Vector2, nameof(Vector2), ReadVector2);

    public static InputValueType<Vector3> Vector3 { get; } =
        InputValueType<Vector3>.BuiltIn(InputValueKind.Vector3, nameof(Vector3), ReadVector3);

    public static InputValueType<Quaternion> Quaternion { get; } =
        InputValueType<Quaternion>.BuiltIn(InputValueKind.Quaternion, nameof(Quaternion), ReadQuaternion);

    public static InputValueType<InputPose> Pose { get; } =
        InputValueType<InputPose>.BuiltIn(InputValueKind.Pose, nameof(Pose), ReadPose);

    private static bool ReadValue(InputValue value, out InputValue result)
    {
        result = value;
        return value.Kind != InputValueKind.None;
    }

    private static bool ReadButton(InputValue value, out bool result) => value.TryGetButton(out result);

    private static bool ReadAxis(InputValue value, out float result) => value.TryGetAxis(out result);

    private static bool ReadVector2(InputValue value, out Vector2 result) => value.TryGetVector2(out result);

    private static bool ReadVector3(InputValue value, out Vector3 result) => value.TryGetVector3(out result);

    private static bool ReadQuaternion(InputValue value, out Quaternion result) => value.TryGetQuaternion(out result);

    private static bool ReadPose(InputValue value, out InputPose result) => value.TryGetPose(out result);
}
