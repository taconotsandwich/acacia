using System.Numerics;

namespace Acacia.Engine.Input;

/// <summary>A tagged input value that can represent buttons, axes, vectors, and future provider value types.</summary>
public readonly struct InputValue
{
    private readonly float _f0;
    private readonly float _f1;
    private readonly float _f2;
    private readonly float _f3;
    private readonly float _f4;
    private readonly float _f5;
    private readonly float _f6;
    private readonly ulong _typeId;
    private readonly ulong _schemaHash;
    private readonly bool _customActuated;
    private readonly byte[]? _customData;

    private InputValue(
        InputValueKind kind,
        float f0,
        float f1,
        float f2,
        float f3,
        float f4,
        float f5,
        float f6,
        ulong typeId,
        ulong schemaHash,
        byte[]? customData,
        bool customActuated = false
    )
    {
        Kind = kind;
        _f0 = f0;
        _f1 = f1;
        _f2 = f2;
        _f3 = f3;
        _f4 = f4;
        _f5 = f5;
        _f6 = f6;
        _typeId = typeId;
        _schemaHash = schemaHash;
        _customActuated = customActuated;
        _customData = customData;
    }

    public static InputValue None => new(InputValueKind.None, 0f, 0f, 0f, 0f, 0f, 0f, 0f, 0UL, 0UL, null);

    public static InputValue FromButton(bool value) =>
        new(InputValueKind.Button, value ? 1f : 0f, 0f, 0f, 0f, 0f, 0f, 0f, 0UL, 0UL, null);

    public static InputValue FromAxis(float value) => CreateAxis(value);

    public static InputValue FromVector2(Vector2 value) => CreateVector2(value);

    public static InputValue FromVector3(Vector3 value) => CreateVector3(value);

    public static InputValue FromQuaternion(Quaternion value) => CreateQuaternion(value);

    public static InputValue FromPose(InputPose value) => CreatePose(value);

    public static InputValue FromCustom(ulong typeId, ulong schemaHash, ReadOnlySpan<byte> data) =>
        FromCustom(typeId, schemaHash, data.Length > 0, data.Length > 0 ? 1f : 0f, data);

    /// <param name="typeId">The id of the value type.</param>
    /// <param name="schemaHash">The hash of the value type's layout.</param>
    /// <param name="isActuated">What <see cref="Button"/> and <see cref="IsActuated"/> read.</param>
    /// <param name="actuationAmount">What <see cref="Axis"/> reads.</param>
    /// <param name="data">The value's bytes.</param>
    public static InputValue FromCustom(
        ulong typeId,
        ulong schemaHash,
        bool isActuated,
        float actuationAmount,
        ReadOnlySpan<byte> data
    ) => CreateCustom(typeId, schemaHash, isActuated, actuationAmount, data);

    internal static InputValue FromNative(byte valueType, float f0, float f1)
    {
        return FromNative(valueType, f0, f1, 0f, 0f, 0f, 0f, 0f);
    }

    internal static InputValue FromNative(
        byte valueType,
        float f0,
        float f1,
        float f2,
        float f3,
        float f4,
        float f5,
        float f6
    )
    {
        return valueType switch
        {
            1 => FromButton(ReadNativeButtonFloat(f0)),
            2 => FromAxis(f0),
            3 => FromVector2(new Vector2(f0, f1)),
            4 => FromVector3(new Vector3(f0, f1, f2)),
            5 => FromQuaternion(new Quaternion(f0, f1, f2, f3)),
            6 => FromPose(new InputPose(new Vector3(f0, f1, f2), new Quaternion(f3, f4, f5, f6))),
            0 => None,
            255 => throw new InvalidOperationException("Native custom input value is missing a schema."),
            _ => throw new InvalidOperationException($"Unknown native input value tag {valueType}."),
        };
    }

    internal static InputValue FromNative(
        byte valueType,
        float f0,
        float f1,
        float f2,
        float f3,
        float f4,
        float f5,
        float f6,
        ulong customTypeId,
        ulong customSchemaHash,
        ReadOnlySpan<byte> payload,
        bool customActuated = false
    )
    {
        if (valueType == 255)
        {
            InputGuards.RequireCustomSchema(customTypeId, customSchemaHash, nameof(InputValue));
            return FromCustom(customTypeId, customSchemaHash, customActuated, f0, payload);
        }

        return FromNative(valueType, f0, f1, f2, f3, f4, f5, f6);
    }

    /// <summary>The stored value shape.</summary>
    public InputValueKind Kind { get; }

    /// <summary>
    /// The editor-declared stable type id when <see cref="Kind"/> is <see cref="InputValueKind.Custom"/>.
    /// </summary>
    public ulong CustomTypeId => Kind == InputValueKind.Custom ? _typeId : 0UL;

    /// <summary>
    /// The editor-declared schema hash when <see cref="Kind"/> is <see cref="InputValueKind.Custom"/>.
    /// </summary>
    public ulong CustomSchemaHash => Kind == InputValueKind.Custom ? _schemaHash : 0UL;

    /// <summary>Whether this value is non-zero or otherwise active.</summary>
    public bool IsActuated =>
        Kind switch
        {
            InputValueKind.Button => _f0 != 0f,
            InputValueKind.Axis => _f0 != 0f,
            InputValueKind.Vector2 => _f0 != 0f || _f1 != 0f,
            InputValueKind.Vector3 => _f0 != 0f || _f1 != 0f || _f2 != 0f,
            InputValueKind.Quaternion => _f0 != 0f || _f1 != 0f || _f2 != 0f || _f3 != 1f,
            InputValueKind.Pose => _f0 != 0f
                || _f1 != 0f
                || _f2 != 0f
                || _f3 != 0f
                || _f4 != 0f
                || _f5 != 0f
                || _f6 != 1f,
            InputValueKind.Custom => _customActuated,
            _ => false,
        };

    /// <summary>Returns this value interpreted as a button actuation.</summary>
    public bool Button => IsActuated;

    /// <summary>
    /// Returns this value interpreted as a scalar axis: a vector's length, and how far a custom value is actuated.
    /// </summary>
    public float Axis =>
        Kind switch
        {
            InputValueKind.Button => _f0 != 0f ? 1f : 0f,
            InputValueKind.Axis => _f0,
            InputValueKind.Vector2 => MathF.Sqrt(_f0 * _f0 + _f1 * _f1),
            InputValueKind.Vector3 => MathF.Sqrt(_f0 * _f0 + _f1 * _f1 + _f2 * _f2),
            InputValueKind.Custom => _f0,
            _ => 0f,
        };

    /// <summary>Returns this value interpreted as a two-dimensional vector.</summary>
    public Vector2 Vector2 =>
        Kind switch
        {
            InputValueKind.Button => new Vector2(_f0 != 0f ? 1f : 0f, 0f),
            InputValueKind.Axis => new Vector2(_f0, 0f),
            InputValueKind.Vector2 => new Vector2(_f0, _f1),
            InputValueKind.Vector3 => new Vector2(_f0, _f1),
            _ => System.Numerics.Vector2.Zero,
        };

    /// <summary>Returns this value interpreted as a three-dimensional vector.</summary>
    public Vector3 Vector3 =>
        Kind switch
        {
            InputValueKind.Vector3 => new Vector3(_f0, _f1, _f2),
            InputValueKind.Vector2 => new Vector3(_f0, _f1, 0f),
            InputValueKind.Axis => new Vector3(_f0, 0f, 0f),
            InputValueKind.Button => new Vector3(_f0 != 0f ? 1f : 0f, 0f, 0f),
            _ => System.Numerics.Vector3.Zero,
        };

    /// <summary>Returns this value interpreted as a quaternion.</summary>
    public Quaternion Quaternion =>
        Kind == InputValueKind.Quaternion ? new Quaternion(_f0, _f1, _f2, _f3) : System.Numerics.Quaternion.Identity;

    /// <summary>Returns this value interpreted as a spatial pose.</summary>
    public InputPose Pose =>
        Kind == InputValueKind.Pose
            ? new InputPose(new Vector3(_f0, _f1, _f2), new Quaternion(_f3, _f4, _f5, _f6))
            : new InputPose(System.Numerics.Vector3.Zero, System.Numerics.Quaternion.Identity);

    /// <summary>Attempts to read this value as an exact button value.</summary>
    public bool TryGetButton(out bool value)
    {
        value = _f0 != 0f;
        return Kind == InputValueKind.Button;
    }

    /// <summary>Attempts to read this value as an exact axis value.</summary>
    public bool TryGetAxis(out float value)
    {
        value = _f0;
        return Kind == InputValueKind.Axis;
    }

    /// <summary>Attempts to read this value as an exact vector2 value.</summary>
    public bool TryGetVector2(out Vector2 value)
    {
        value = new Vector2(_f0, _f1);
        return Kind == InputValueKind.Vector2;
    }

    /// <summary>Attempts to read this value as an exact vector3 value.</summary>
    public bool TryGetVector3(out Vector3 value)
    {
        value = new Vector3(_f0, _f1, _f2);
        return Kind == InputValueKind.Vector3;
    }

    /// <summary>Attempts to read this value as an exact quaternion value.</summary>
    public bool TryGetQuaternion(out Quaternion value)
    {
        value = new Quaternion(_f0, _f1, _f2, _f3);
        return Kind == InputValueKind.Quaternion;
    }

    /// <summary>Attempts to read this value as an exact pose value.</summary>
    public bool TryGetPose(out InputPose value)
    {
        value = new InputPose(new Vector3(_f0, _f1, _f2), new Quaternion(_f3, _f4, _f5, _f6));
        return Kind == InputValueKind.Pose;
    }

    /// <summary>Attempts to read this value as editor-defined custom bytes.</summary>
    public bool TryGetCustom(ulong typeId, ulong schemaHash, out ReadOnlyMemory<byte> data)
    {
        if (Kind == InputValueKind.Custom && _typeId == typeId && _schemaHash == schemaHash && _customData != null)
        {
            data = _customData;
            return true;
        }

        data = ReadOnlyMemory<byte>.Empty;
        return false;
    }

    private static InputValue CreateAxis(float value)
    {
        RuntimeReferenceGuards.RequireFinite(value, nameof(value));
        return new(InputValueKind.Axis, value, 0f, 0f, 0f, 0f, 0f, 0f, 0UL, 0UL, null);
    }

    private static InputValue CreateVector2(Vector2 value)
    {
        RuntimeReferenceGuards.RequireFiniteComponents(value, nameof(value));
        return new(InputValueKind.Vector2, value.X, value.Y, 0f, 0f, 0f, 0f, 0f, 0UL, 0UL, null);
    }

    private static InputValue CreateVector3(Vector3 value)
    {
        RuntimeReferenceGuards.RequireFiniteComponents(value, nameof(value));
        return new(InputValueKind.Vector3, value.X, value.Y, value.Z, 0f, 0f, 0f, 0f, 0UL, 0UL, null);
    }

    private static InputValue CreateQuaternion(Quaternion value)
    {
        InputGuards.RequireFinite(value, nameof(value));
        return new(InputValueKind.Quaternion, value.X, value.Y, value.Z, value.W, 0f, 0f, 0f, 0UL, 0UL, null);
    }

    private static InputValue CreatePose(InputPose value)
    {
        InputGuards.RequireFinite(value, nameof(value));
        return new(
            InputValueKind.Pose,
            value.Position.X,
            value.Position.Y,
            value.Position.Z,
            value.Rotation.X,
            value.Rotation.Y,
            value.Rotation.Z,
            value.Rotation.W,
            0UL,
            0UL,
            null
        );
    }

    private static InputValue CreateCustom(
        ulong typeId,
        ulong schemaHash,
        bool isActuated,
        float actuationAmount,
        ReadOnlySpan<byte> data
    )
    {
        InputGuards.RequireCustomSchema(typeId, schemaHash, nameof(InputValue));
        RuntimeReferenceGuards.RequireFinite(actuationAmount, nameof(actuationAmount));
        return new(
            InputValueKind.Custom,
            actuationAmount,
            0f,
            0f,
            0f,
            0f,
            0f,
            0f,
            typeId,
            schemaHash,
            data.ToArray(),
            isActuated
        );
    }

    private static bool ReadNativeButtonFloat(float value)
    {
        InputGuards.RequireButtonFloat(value, nameof(value));
        return value != 0f;
    }
}
