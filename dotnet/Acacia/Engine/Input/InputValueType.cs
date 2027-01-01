using System.ComponentModel;

namespace Acacia.Engine.Input;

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
        InputValueReader<T> reader
    )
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

    public static InputValueType<T> BuiltIn(InputValueKind kind, string name, InputValueReader<T> reader)
    {
        InputGuards.RequireValueKind(kind, nameof(kind));
        if (kind == InputValueKind.Custom)
            throw new ArgumentOutOfRangeException(nameof(kind), kind, "Use Custom for custom input value schemas.");
        InputGuards.RequireName(name, nameof(name));
        ArgumentNullException.ThrowIfNull(reader);
        return new(kind, name, 0UL, 0UL, 0, reader);
    }

    [EditorBrowsable(EditorBrowsableState.Never)]
    public static InputValueType<T> Custom(
        string name,
        ulong typeId,
        ulong schemaHash,
        int payloadSize,
        InputValueReader<T> reader
    )
    {
        InputGuards.RequireName(name, nameof(name));
        InputGuards.RequireCustomSchema(typeId, schemaHash, nameof(InputValueType<T>));
        if (payloadSize < 0)
            throw new ArgumentOutOfRangeException(
                nameof(payloadSize),
                payloadSize,
                "Custom input payload size must be non-negative."
            );
        ArgumentNullException.ThrowIfNull(reader);
        return new(InputValueKind.Custom, name, typeId, schemaHash, payloadSize, reader);
    }

    /// <summary>The same value type, read as an untyped value.</summary>
    internal InputValueType<InputValue> AsUntyped() =>
        InputValueType<InputValue>.Untyped(Kind, TypeId, SchemaHash, Name);

    /// <summary>A value type of <paramref name="kind"/> that reads every value as it is.</summary>
    internal static InputValueType<InputValue> Untyped(
        InputValueKind kind,
        ulong typeId,
        ulong schemaHash,
        string? name = null
    ) => new InputValueType<InputValue>(kind, name ?? kind.ToString(), typeId, schemaHash, 0, ReadUntyped);

    private static bool ReadUntyped(InputValue value, out InputValue result)
    {
        result = value;
        return true;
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
                "Custom input payload size must be non-negative."
            );
        if (_reader == null)
            throw new ArgumentException("Input value type must have a reader.", name);
    }
}
