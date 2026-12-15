#nullable enable

namespace Acacia.Engine.Behavior;

/// <summary>Identifies the kind of a typed task configuration value.</summary>
public enum BehaviorTaskValueKind : byte
{
    /// <summary>A <see cref="bool"/>.</summary>
    Bool = 1,

    /// <summary>An <see cref="int"/>.</summary>
    Int = 2,

    /// <summary>A finite <see cref="float"/>.</summary>
    Float = 3,

    /// <summary>A <see cref="string"/>.</summary>
    String = 4,

    /// <summary>A choice (enum) value, held as its member name so reordering keeps authored graphs valid.</summary>
    Choice = 5,

    /// <summary>An asset reference, held as its identifier.</summary>
    AssetRef = 6,

    /// <summary>A typed identifier, held as its <see cref="uint"/> value.</summary>
    Identifier = 7,
}

/// <summary>One typed configuration value authored on a task node.</summary>
public readonly struct BehaviorTaskValue : IEquatable<BehaviorTaskValue>
{
    private readonly uint _scalar;
    private readonly string? _text;
    private readonly Guid _asset;

    private BehaviorTaskValue(BehaviorTaskValueKind kind, uint scalar = 0, string? text = null, Guid asset = default)
    {
        Kind = kind;
        _scalar = scalar;
        _text = text;
        _asset = asset;
    }

    /// <summary>Gets the kind of this value.</summary>
    public BehaviorTaskValueKind Kind { get; }

    internal bool AsBool => _scalar != 0;

    internal int AsInt => unchecked((int)_scalar);

    internal float AsFloat => BitConverter.UInt32BitsToSingle(_scalar);

    internal string AsText => _text!;

    internal Guid AsAsset => _asset;

    internal uint AsIdentifier => _scalar;

    /// <summary>Creates a <see cref="BehaviorTaskValueKind.Bool"/> value.</summary>
    public static BehaviorTaskValue Bool(bool value) => new(BehaviorTaskValueKind.Bool, value ? 1u : 0u);

    /// <summary>Creates a <see cref="BehaviorTaskValueKind.Int"/> value.</summary>
    public static BehaviorTaskValue Int(int value) => new(BehaviorTaskValueKind.Int, unchecked((uint)value));

    /// <summary>Creates a <see cref="BehaviorTaskValueKind.Float"/> value.</summary>
    /// <exception cref="ArgumentOutOfRangeException"><paramref name="value"/> is not finite.</exception>
    public static BehaviorTaskValue Float(float value)
    {
        RuntimeReferenceGuards.RequireFinite(value, nameof(value));
        return new(BehaviorTaskValueKind.Float, BitConverter.SingleToUInt32Bits(value));
    }

    /// <summary>Creates a <see cref="BehaviorTaskValueKind.String"/> value.</summary>
    public static BehaviorTaskValue String(string value)
    {
        ArgumentNullException.ThrowIfNull(value);
        return new(BehaviorTaskValueKind.String, text: value);
    }

    /// <summary>Creates a <see cref="BehaviorTaskValueKind.Choice"/> value from a member name.</summary>
    public static BehaviorTaskValue Choice(string member)
    {
        BehaviorGuards.RequireName(member, nameof(member));
        return new(BehaviorTaskValueKind.Choice, text: member);
    }

    /// <summary>Creates a <see cref="BehaviorTaskValueKind.AssetRef"/> value.</summary>
    public static BehaviorTaskValue AssetRef(AssetId asset) =>
        new(BehaviorTaskValueKind.AssetRef, asset: asset.Value);

    /// <summary>Creates a <see cref="BehaviorTaskValueKind.Identifier"/> value.</summary>
    public static BehaviorTaskValue Identifier(uint value) => new(BehaviorTaskValueKind.Identifier, value);

    /// <inheritdoc/>
    public bool Equals(BehaviorTaskValue other) =>
        Kind == other.Kind &&
        _scalar == other._scalar &&
        string.Equals(_text, other._text, StringComparison.Ordinal) &&
        _asset == other._asset;

    /// <inheritdoc/>
    public override bool Equals(object? obj) => obj is BehaviorTaskValue other && Equals(other);

    /// <inheritdoc/>
    public override int GetHashCode() => HashCode.Combine(Kind, _scalar, _text, _asset);
}

/// <summary>
/// The typed configuration values authored on one task node. Immutable; two configurations are equal
/// when they encode to the same bytes, which is also how the native graph tells nodes apart.
/// </summary>
/// <remarks>
/// Encoded as a <c>u32</c> field count, then per field in ascending UTF-8 byte order of its name: a
/// <c>u32</c>-length UTF-8 name, a <see cref="BehaviorTaskValueKind"/> byte, and the payload: one byte
/// (0 or 1) for bool, little-endian <c>i32</c>, <c>f32</c> or <c>u32</c> for int, float and identifier,
/// a <c>u32</c>-length UTF-8 string for string and enum, and the 16 big-endian UUID bytes for an asset.
/// </remarks>
public sealed class BehaviorTaskConfig : IEquatable<BehaviorTaskConfig>
{
    private readonly KeyValuePair<string, BehaviorTaskValue>[] _values;
    private readonly byte[] _bytes;

    private BehaviorTaskConfig(KeyValuePair<string, BehaviorTaskValue>[] sorted)
    {
        _values = sorted;
        _bytes = Encode(sorted);
    }

    /// <summary>Gets the configuration with no values.</summary>
    public static BehaviorTaskConfig Empty { get; } =
        new(Array.Empty<KeyValuePair<string, BehaviorTaskValue>>());

    /// <summary>Gets the values, in encoded order.</summary>
    public IReadOnlyList<KeyValuePair<string, BehaviorTaskValue>> Values => Array.AsReadOnly(_values);

    /// <summary>Returns a configuration with <paramref name="name"/> set to <paramref name="value"/>.</summary>
    public BehaviorTaskConfig With(string name, BehaviorTaskValue value)
    {
        BehaviorGuards.RequireName(name, nameof(name));
        if (value.Kind == default)
        {
            throw new ArgumentException("A task configuration value must have a kind.", nameof(value));
        }

        var next = new List<KeyValuePair<string, BehaviorTaskValue>>(_values.Length + 1);
        foreach (KeyValuePair<string, BehaviorTaskValue> entry in _values)
        {
            if (!string.Equals(entry.Key, name, StringComparison.Ordinal))
            {
                next.Add(entry);
            }
        }

        next.Add(new KeyValuePair<string, BehaviorTaskValue>(name, value));
        next.Sort(static (left, right) => CompareNames(left.Key, right.Key));
        return new BehaviorTaskConfig(next.ToArray());
    }

    /// <summary>Gets the value authored for <paramref name="name"/>.</summary>
    public bool TryGet(string name, out BehaviorTaskValue value)
    {
        foreach (KeyValuePair<string, BehaviorTaskValue> entry in _values)
        {
            if (string.Equals(entry.Key, name, StringComparison.Ordinal))
            {
                value = entry.Value;
                return true;
            }
        }

        value = default;
        return false;
    }

    /// <inheritdoc/>
    public bool Equals(BehaviorTaskConfig? other) =>
        other is not null && _bytes.AsSpan().SequenceEqual(other._bytes);

    /// <inheritdoc/>
    public override bool Equals(object? obj) => Equals(obj as BehaviorTaskConfig);

    /// <inheritdoc/>
    public override int GetHashCode()
    {
        var hash = new HashCode();
        hash.AddBytes(_bytes);
        return hash.ToHashCode();
    }

    internal byte[] ToBytes() => _bytes;

    /// <summary>Decodes a node's configuration, refusing anything <see cref="ToBytes"/> would not produce.</summary>
    /// <exception cref="InvalidDataException">The bytes are malformed.</exception>
    internal static BehaviorTaskConfig FromBytes(byte[] bytes)
    {
        ArgumentNullException.ThrowIfNull(bytes);
        try
        {
            using var stream = new MemoryStream(bytes, writable: false);
            using var reader = new BinaryReader(stream, RuntimeReferenceGuards.StrictUtf8, leaveOpen: true);

            uint count = reader.ReadUInt32();
            if (count > bytes.Length)
            {
                throw new InvalidDataException("Behavior task configuration field count is too large.");
            }

            var values = new KeyValuePair<string, BehaviorTaskValue>[(int)count];
            for (var index = 0; index < values.Length; index++)
            {
                string name = ReadText(reader);
                BehaviorGuards.RequireName(name, nameof(name));
                if (index > 0 && CompareNames(values[index - 1].Key, name) >= 0)
                {
                    throw new InvalidDataException(
                        $"Behavior task configuration field '{name}' is duplicated or out of order.");
                }

                values[index] = new KeyValuePair<string, BehaviorTaskValue>(name, ReadValue(reader));
            }

            if (stream.Position != stream.Length)
            {
                throw new InvalidDataException("Behavior task configuration has trailing bytes.");
            }

            return values.Length == 0 ? Empty : new BehaviorTaskConfig(values);
        }
        catch (EndOfStreamException failure)
        {
            throw new InvalidDataException("Behavior task configuration ended unexpectedly.", failure);
        }
        catch (ArgumentException failure)
        {
            // Covers invalid UTF-8 and every value the factories refuse.
            throw new InvalidDataException("Behavior task configuration contains an invalid value.", failure);
        }
    }

    private static BehaviorTaskValue ReadValue(BinaryReader reader)
    {
        byte kind = reader.ReadByte();
        switch ((BehaviorTaskValueKind)kind)
        {
            case BehaviorTaskValueKind.Bool:
                return reader.ReadByte() switch
                {
                    0 => BehaviorTaskValue.Bool(false),
                    1 => BehaviorTaskValue.Bool(true),
                    var other => throw new InvalidDataException(
                        $"Behavior task configuration contains invalid bool byte {other}."),
                };
            case BehaviorTaskValueKind.Int:
                return BehaviorTaskValue.Int(reader.ReadInt32());
            case BehaviorTaskValueKind.Float:
                return BehaviorTaskValue.Float(reader.ReadSingle());
            case BehaviorTaskValueKind.String:
                return BehaviorTaskValue.String(ReadText(reader));
            case BehaviorTaskValueKind.Choice:
                return BehaviorTaskValue.Choice(ReadText(reader));
            case BehaviorTaskValueKind.AssetRef:
                byte[] asset = reader.ReadBytes(16);
                if (asset.Length != 16)
                {
                    throw new EndOfStreamException();
                }

                return BehaviorTaskValue.AssetRef(new AssetId(new Guid(asset, bigEndian: true)));
            case BehaviorTaskValueKind.Identifier:
                return BehaviorTaskValue.Identifier(reader.ReadUInt32());
            default:
                throw new InvalidDataException(
                    $"Behavior task configuration contains unknown value kind {kind}.");
        }
    }

    private static string ReadText(BinaryReader reader)
    {
        uint length = reader.ReadUInt32();
        if (length > reader.BaseStream.Length - reader.BaseStream.Position)
        {
            throw new EndOfStreamException();
        }

        return RuntimeReferenceGuards.StrictUtf8.GetString(reader.ReadBytes((int)length));
    }

    private static byte[] Encode(KeyValuePair<string, BehaviorTaskValue>[] values)
    {
        using var stream = new MemoryStream();
        using var writer = new BinaryWriter(stream, RuntimeReferenceGuards.StrictUtf8, leaveOpen: true);
        writer.Write((uint)values.Length);
        foreach ((string name, BehaviorTaskValue value) in values)
        {
            WriteText(writer, name);
            writer.Write((byte)value.Kind);
            WriteValue(writer, value);
        }

        writer.Flush();
        return stream.ToArray();
    }

    private static void WriteValue(BinaryWriter writer, BehaviorTaskValue value)
    {
        switch (value.Kind)
        {
            case BehaviorTaskValueKind.Bool:
                writer.Write((byte)(value.AsBool ? 1 : 0));
                break;
            case BehaviorTaskValueKind.Int:
                writer.Write(value.AsInt);
                break;
            case BehaviorTaskValueKind.Float:
                writer.Write(value.AsFloat);
                break;
            case BehaviorTaskValueKind.String:
            case BehaviorTaskValueKind.Choice:
                WriteText(writer, value.AsText);
                break;
            case BehaviorTaskValueKind.AssetRef:
                writer.Write(value.AsAsset.ToByteArray(bigEndian: true));
                break;
            case BehaviorTaskValueKind.Identifier:
                writer.Write(value.AsIdentifier);
                break;
            default:
                throw new InvalidOperationException($"Unknown task configuration value kind {value.Kind}.");
        }
    }

    private static void WriteText(BinaryWriter writer, string text)
    {
        byte[] bytes = RuntimeReferenceGuards.StrictUtf8.GetBytes(text);
        writer.Write((uint)bytes.Length);
        writer.Write(bytes);
    }

    private static int CompareNames(string left, string right) =>
        RuntimeReferenceGuards.StrictUtf8.GetBytes(left).AsSpan().SequenceCompareTo(RuntimeReferenceGuards.StrictUtf8.GetBytes(right));
}
