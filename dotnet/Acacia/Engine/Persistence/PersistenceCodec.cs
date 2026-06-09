using System.Text;

namespace Acacia.Engine.Persistence;

public static class PersistenceCodec
{
    public static string StorageName(string name)
    {
        RuntimeReferenceGuards.RequireName(name, nameof(name));

        var builder = new StringBuilder(name.Length + 4);
        for (int i = 0; i < name.Length; i++)
        {
            char ch = name[i];
            if (char.IsUpper(ch))
            {
                if (i > 0)
                    builder.Append('_');
                builder.Append(char.ToLowerInvariant(ch));
            }
            else
            {
                builder.Append(ch);
            }
        }

        return builder.ToString();
    }

    public static byte[] EncodeFieldMap(IReadOnlyDictionary<string, FieldPayload> fields)
    {
        ArgumentNullException.ThrowIfNull(fields);
        using var stream = new MemoryStream();
        using var writer = new BinaryWriter(stream, RuntimeReferenceGuards.StrictUtf8, leaveOpen: true);
        var entries = fields.OrderBy(pair => pair.Key, StringComparer.Ordinal).ToArray();

        writer.Write((uint)entries.Length);
        foreach (var pair in entries)
        {
            RequireStorageName(pair.Key);
            ValidatePayload(pair.Value);
            byte[] nameBytes = RuntimeReferenceGuards.StrictUtf8.GetBytes(pair.Key);
            if (nameBytes.Length > ushort.MaxValue)
                throw new NotSupportedException($"Save field name '{pair.Key}' is too long.");

            writer.Write((ushort)nameBytes.Length);
            writer.Write(nameBytes);
            writer.Write((byte)pair.Value.Type);
            writer.Write((uint)pair.Value.Payload.Length);
            writer.Write(pair.Value.Payload);
        }

        writer.Flush();
        return stream.ToArray();
    }

    public static Dictionary<string, FieldPayload> DecodeFieldMap(ReadOnlySpan<byte> bytes)
    {
        using var stream = new MemoryStream(bytes.ToArray());
        using var reader = new BinaryReader(stream, RuntimeReferenceGuards.StrictUtf8);

        try
        {
            uint count = reader.ReadUInt32();
            var fields = new Dictionary<string, FieldPayload>(
                ToIntLength(count, "field count"),
                StringComparer.Ordinal);
            for (uint i = 0; i < count; i++)
            {
                ushort nameLen = reader.ReadUInt16();
                string name = RuntimeReferenceGuards.StrictUtf8.GetString(
                    ReadExactBytes(reader, nameLen, "field name"));
                RequireStorageName(name);
                var fieldType = (PersistenceFieldType)reader.ReadByte();
                EnsureDefinedFieldType(fieldType);
                uint payloadLen = reader.ReadUInt32();
                byte[] payload = ReadExactBytes(
                    reader,
                    ToIntLength(payloadLen, "field payload length"),
                    "field payload");
                if (!fields.TryAdd(name, new FieldPayload(fieldType, payload)))
                    throw new InvalidDataException($"Save field buffer contains duplicate field '{name}'.");
            }

            if (reader.BaseStream.Position != reader.BaseStream.Length)
                throw new InvalidDataException("Save field buffer has trailing bytes.");

            return fields;
        }
        catch (EndOfStreamException ex)
        {
            throw new InvalidDataException("Save field buffer ended unexpectedly.", ex);
        }
    }

    public static FieldPayload EncodeBool(bool value)
    {
        return new FieldPayload(PersistenceFieldType.Bool, new[] { (byte)(value ? 1 : 0) });
    }

    public static FieldPayload EncodeInt32(int value)
    {
        return new FieldPayload(PersistenceFieldType.Int32, BitConverter.GetBytes(value));
    }

    public static FieldPayload EncodeInt64(long value)
    {
        return new FieldPayload(PersistenceFieldType.Int64, BitConverter.GetBytes(value));
    }

    public static FieldPayload EncodeFloat32(float value)
    {
        return new FieldPayload(PersistenceFieldType.Float32, BitConverter.GetBytes(value));
    }

    public static FieldPayload EncodeFloat64(double value)
    {
        return new FieldPayload(PersistenceFieldType.Float64, BitConverter.GetBytes(value));
    }

    public static FieldPayload EncodeString(string? value)
    {
        return new FieldPayload(
            PersistenceFieldType.String,
            RuntimeReferenceGuards.StrictUtf8.GetBytes(value ?? string.Empty));
    }

    public static FieldPayload EncodeEnum(string value)
    {
        RuntimeReferenceGuards.RequireName(value, nameof(value));
        return new FieldPayload(PersistenceFieldType.Enum, RuntimeReferenceGuards.StrictUtf8.GetBytes(value));
    }

    public static FieldPayload EncodeObject(byte[] encodedObject)
    {
        ArgumentNullException.ThrowIfNull(encodedObject);
        return new FieldPayload(PersistenceFieldType.Object, encodedObject);
    }

    public static FieldPayload EncodeArray(IReadOnlyList<FieldPayload> values)
    {
        using var stream = new MemoryStream();
        using var writer = new BinaryWriter(stream, RuntimeReferenceGuards.StrictUtf8, leaveOpen: true);
        writer.Write((uint)values.Count);
        foreach (var value in values)
        {
            ValidatePayload(value);
            writer.Write((byte)value.Type);
            writer.Write((uint)value.Payload.Length);
            writer.Write(value.Payload);
        }

        writer.Flush();
        return new FieldPayload(PersistenceFieldType.Array, stream.ToArray());
    }

    public static FieldPayload EncodeUntypedField(object value, string fieldName)
    {
        ArgumentNullException.ThrowIfNull(value);

        return value switch
        {
            bool typed => EncodeBool(typed),
            int typed => EncodeInt32(typed),
            long typed => EncodeInt64(typed),
            float typed => EncodeFloat32(typed),
            double typed => EncodeFloat64(typed),
            string typed => EncodeString(typed),
            Enum typed => EncodeEnum(typed.ToString()),
            _ => throw new NotSupportedException(
                $"Save field '{fieldName}' uses an unsupported migration value type."),
        };
    }

    public static bool DecodeBool(FieldPayload field)
    {
        EnsureFieldType(field, PersistenceFieldType.Bool, "bool");
        if (field.Payload.Length != 1)
            throw new InvalidDataException("Boolean field payload must be exactly 1 byte.");
        if (field.Payload[0] > 1)
            throw new InvalidDataException($"Boolean field payload must be 0 or 1, got {field.Payload[0]}.");
        return field.Payload[0] != 0;
    }

    public static int DecodeInt32(FieldPayload field)
    {
        // The on-disk form is TOML, which has a single 64-bit integer type, so a value originally
        // written as Int32 round-trips back tagged Int64 (the storage canonicalization performed by
        // the native toml bridge). Accept the widened storage kind and narrow it, rejecting only a
        // value that does not fit -- narrowing an i32-origin value is lossless.
        EnsureDefinedFieldType(field.Type);
        if (field.Payload is null)
            throw new InvalidDataException("Field payload must not be null.");
        switch (field.Type)
        {
            case PersistenceFieldType.Int32:
                return BitConverter.ToInt32(ReadFixed(field.Payload, 4, "Int32"));
            case PersistenceFieldType.Int64:
                long wide = BitConverter.ToInt64(ReadFixed(field.Payload, 8, "Int64"));
                if (wide < int.MinValue || wide > int.MaxValue)
                    throw new InvalidDataException($"Int32 field value {wide} is out of range.");
                return (int)wide;
            default:
                throw new InvalidDataException(
                    $"Field encoded as {field.Type} cannot be decoded as 'Int32'.");
        }
    }

    public static long DecodeInt64(FieldPayload field)
    {
        EnsureFieldType(field, PersistenceFieldType.Int64, "Int64");
        return BitConverter.ToInt64(ReadFixed(field.Payload, 8, "Int64"));
    }

    public static float DecodeFloat32(FieldPayload field)
    {
        // TOML stores all floats as 64-bit, so a value originally written as Float32 round-trips
        // back tagged Float64 (storage canonicalization). Accept the widened kind and narrow it --
        // an f32-origin value widened to f64 narrows back exactly.
        EnsureDefinedFieldType(field.Type);
        if (field.Payload is null)
            throw new InvalidDataException("Field payload must not be null.");
        switch (field.Type)
        {
            case PersistenceFieldType.Float32:
                return BitConverter.ToSingle(ReadFixed(field.Payload, 4, "Float32"));
            case PersistenceFieldType.Float64:
                return (float)BitConverter.ToDouble(ReadFixed(field.Payload, 8, "Float64"));
            default:
                throw new InvalidDataException(
                    $"Field encoded as {field.Type} cannot be decoded as 'Float32'.");
        }
    }

    public static double DecodeFloat64(FieldPayload field)
    {
        EnsureFieldType(field, PersistenceFieldType.Float64, "Float64");
        return BitConverter.ToDouble(ReadFixed(field.Payload, 8, "Float64"));
    }

    public static string DecodeString(FieldPayload field)
    {
        EnsureFieldType(field, PersistenceFieldType.String, "string");
        return RuntimeReferenceGuards.StrictUtf8.GetString(field.Payload);
    }

    public static string DecodeEnum(FieldPayload field)
    {
        // Enums are stored as their name string; TOML has no distinct enum type, so the value
        // round-trips back tagged String (storage canonicalization). Accept either kind.
        EnsureDefinedFieldType(field.Type);
        if (field.Type is not (PersistenceFieldType.Enum or PersistenceFieldType.String))
            throw new InvalidDataException(
                $"Field encoded as {field.Type} cannot be decoded as 'enum'.");
        if (field.Payload is null)
            throw new InvalidDataException("Field payload must not be null.");
        string value = RuntimeReferenceGuards.StrictUtf8.GetString(field.Payload);
        RuntimeReferenceGuards.RequireName(value, "enum");
        return value;
    }

    public static byte[] DecodeObject(FieldPayload field)
    {
        EnsureFieldType(field, PersistenceFieldType.Object, "object");
        return field.Payload;
    }

    public static List<FieldPayload> DecodeArray(FieldPayload field)
    {
        EnsureFieldType(field, PersistenceFieldType.Array, "array");
        using var stream = new MemoryStream(field.Payload);
        using var reader = new BinaryReader(stream, RuntimeReferenceGuards.StrictUtf8);

        uint count;
        try
        {
            count = reader.ReadUInt32();
        }
        catch (EndOfStreamException ex)
        {
            throw new InvalidDataException("Save array payload ended unexpectedly.", ex);
        }

        var values = new List<FieldPayload>(ToIntLength(count, "array item count"));
        for (uint i = 0; i < count; i++)
        {
            try
            {
                var fieldType = (PersistenceFieldType)reader.ReadByte();
                EnsureDefinedFieldType(fieldType);
                uint payloadLen = reader.ReadUInt32();
                byte[] itemPayload = ReadExactBytes(
                    reader,
                    ToIntLength(payloadLen, "array item payload length"),
                    "array item payload");
                values.Add(new FieldPayload(fieldType, itemPayload));
            }
            catch (EndOfStreamException ex)
            {
                throw new InvalidDataException("Save array payload ended unexpectedly.", ex);
            }
        }

        if (reader.BaseStream.Position != reader.BaseStream.Length)
            throw new InvalidDataException("Save array payload has trailing bytes.");

        return values;
    }

    private static byte[] ReadFixed(byte[] payload, int length, string label)
    {
        if (payload is null)
            throw new InvalidDataException($"{label} field payload must not be null.");
        if (payload.Length != length)
            throw new InvalidDataException($"{label} field payload must be exactly {length} bytes.");
        return payload;
    }

    private static byte[] ReadExactBytes(BinaryReader reader, int count, string label)
    {
        byte[] bytes = reader.ReadBytes(count);
        if (bytes.Length != count)
        {
            throw new InvalidDataException(
                $"Save field buffer ended unexpectedly while reading {label}.");
        }
        return bytes;
    }

    private static void EnsureFieldType(
        FieldPayload field,
        PersistenceFieldType expectedType,
        string targetType)
    {
        EnsureDefinedFieldType(field.Type);
        if (field.Payload is null)
            throw new InvalidDataException("Field payload must not be null.");
        if (field.Type != expectedType)
        {
            throw new InvalidDataException(
                $"Field encoded as {field.Type} cannot be decoded as '{targetType}'.");
        }
    }

    private static void ValidatePayload(FieldPayload field)
    {
        EnsureDefinedFieldType(field.Type);
        if (field.Payload is null)
            throw new InvalidDataException("Field payload must not be null.");
    }

    private static void EnsureDefinedFieldType(PersistenceFieldType fieldType)
    {
        if (!Enum.IsDefined(fieldType))
            throw new InvalidDataException($"Invalid persistence field type byte {(byte)fieldType}.");
    }

    private static void RequireStorageName(string value)
    {
        RuntimeReferenceGuards.RequireName(value, "field name");
        if (value.AsSpan().IndexOfAny('\0', '/', '\\') >= 0)
            throw new ArgumentException("Save field names must not contain path separators or null characters.", nameof(value));
    }

    private static int ToIntLength(uint length, string label)
    {
        if (length > int.MaxValue)
            throw new InvalidDataException($"Save {label} exceeds supported length.");
        return (int)length;
    }

    public readonly record struct FieldPayload(PersistenceFieldType Type, byte[] Payload);

    public enum PersistenceFieldType : byte
    {
        Bool = 0,
        Int32 = 1,
        Int64 = 2,
        Float32 = 3,
        Float64 = 4,
        String = 5,
        Enum = 6,
        Array = 7,
        Object = 8,
    }
}
