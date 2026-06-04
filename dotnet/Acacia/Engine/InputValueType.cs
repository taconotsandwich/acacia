using System.Numerics;

namespace Acacia.Engine;

/// <summary>Reads a typed value from a tagged input value.</summary>
public delegate bool InputValueReader<T>(InputValue value, out T result);

/// <summary>An editor-declared input value schema with a typed managed reader.</summary>
public readonly struct InputValueType<T>
{
    private readonly InputValueReader<T>? _reader;

    private InputValueType(
        InputValueKind kind,
        string name,
        ulong typeId,
        ulong schemaHash,
        int payloadSize,
        InputValueReader<T> reader)
    {
        Kind = kind;
        Name = name;
        TypeId = typeId;
        SchemaHash = schemaHash;
        PayloadSize = payloadSize;
        _reader = reader;
    }

    /// <summary>The native storage class used to validate action bindings.</summary>
    public InputValueKind Kind { get; }

    /// <summary>The editor-declared value type name.</summary>
    public string Name { get; }

    /// <summary>A stable editor-generated id for custom value schemas.</summary>
    public ulong TypeId { get; }

    /// <summary>A stable editor-generated hash of the custom value schema layout.</summary>
    public ulong SchemaHash { get; }

    /// <summary>The exact byte size for custom payloads, or 0 for built-in schemas.</summary>
    public int PayloadSize { get; }

    public static InputValueType<T> BuiltIn(
        InputValueKind kind,
        string name,
        InputValueReader<T> reader)
    {
        InputGuards.RequireValueKind(kind, nameof(kind));
        if (kind == InputValueKind.Custom)
            throw new ArgumentOutOfRangeException(nameof(kind), kind, "Use Custom for custom input value schemas.");
        InputGuards.RequireName(name, nameof(name));
        ArgumentNullException.ThrowIfNull(reader);
        return new(kind, name, 0UL, 0UL, 0, reader);
    }

    public static InputValueType<T> Custom(
        string name,
        ulong typeId,
        ulong schemaHash,
        int payloadSize,
        InputValueReader<T> reader)
    {
        InputGuards.RequireName(name, nameof(name));
        InputGuards.RequireCustomSchema(typeId, schemaHash, nameof(InputValueType<T>));
        if (payloadSize < 0)
            throw new ArgumentOutOfRangeException(nameof(payloadSize), payloadSize, "Custom input payload size must be non-negative.");
        ArgumentNullException.ThrowIfNull(reader);
        return new(InputValueKind.Custom, name, typeId, schemaHash, payloadSize, reader);
    }

    public bool TryRead(InputValue value, out T result)
    {
        if (_reader != null && _reader(value, out result))
            return true;

        result = default!;
        return false;
    }

    internal void Validate(string name)
    {
        InputGuards.RequireValueKind(Kind, $"{name}.{nameof(Kind)}");
        InputGuards.RequireName(Name, $"{name}.{nameof(Name)}");
        if (Kind == InputValueKind.Custom)
            InputGuards.RequireCustomSchema(TypeId, SchemaHash, name);
        if (PayloadSize < 0)
            throw new ArgumentOutOfRangeException(
                $"{name}.{nameof(PayloadSize)}",
                PayloadSize,
                "Custom input payload size must be non-negative.");
        if (_reader == null)
            throw new ArgumentException("Input value type must have a reader.", name);
    }
}

/// <summary>Built-in input value schemas. Editor-generated schemas are emitted under generated action classes.</summary>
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

    private static bool ReadQuaternion(InputValue value, out Quaternion result) =>
        value.TryGetQuaternion(out result);

    private static bool ReadPose(InputValue value, out InputPose result) => value.TryGetPose(out result);
}
