using System.Text;

namespace Acacia.Engine.Persistence;

public static class PersistenceCodec
{
    public static string StorageName(string name)
    {
        if (string.IsNullOrEmpty(name))
            return name;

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
        using var stream = new MemoryStream();
        using var writer = new BinaryWriter(stream, Encoding.UTF8, leaveOpen: true);
        var entries = fields.OrderBy(pair => pair.Key, StringComparer.Ordinal).ToArray();

        writer.Write((uint)entries.Length);
        foreach (var pair in entries)
        {
            byte[] nameBytes = Encoding.UTF8.GetBytes(pair.Key);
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
        using var reader = new BinaryReader(stream, Encoding.UTF8);

        try
        {
            uint count = reader.ReadUInt32();
            var fields = new Dictionary<string, FieldPayload>((int)count, StringComparer.Ordinal);
            for (uint i = 0; i < count; i++)
            {
                ushort nameLen = reader.ReadUInt16();
                string name = Encoding.UTF8.GetString(ReadExactBytes(reader, nameLen, "field name"));
                var fieldType = (PersistenceFieldType)reader.ReadByte();
                uint payloadLen = reader.ReadUInt32();
                byte[] payload = ReadExactBytes(reader, checked((int)payloadLen), "field payload");
                fields[name] = new FieldPayload(fieldType, payload);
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
            Encoding.UTF8.GetBytes(value ?? string.Empty));
    }

    public static FieldPayload EncodeEnum(string value)
    {
        return new FieldPayload(PersistenceFieldType.Enum, Encoding.UTF8.GetBytes(value));
    }

    public static FieldPayload EncodeObject(byte[] encodedObject)
    {
        return new FieldPayload(PersistenceFieldType.Object, encodedObject);
    }

    public static FieldPayload EncodeArray(IReadOnlyList<FieldPayload> values)
    {
        using var stream = new MemoryStream();
        using var writer = new BinaryWriter(stream, Encoding.UTF8, leaveOpen: true);
        writer.Write((uint)values.Count);
        foreach (var value in values)
        {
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
        return field.Payload[0] != 0;
    }

    public static int DecodeInt32(FieldPayload field)
    {
        return field.Type switch
        {
            PersistenceFieldType.Int32 => BitConverter.ToInt32(ReadFixed(field.Payload, 4, "Int32")),
            PersistenceFieldType.Int64 => checked((int)BitConverter.ToInt64(ReadFixed(field.Payload, 8, "Int64"))),
            _ => throw new InvalidDataException($"Field type {field.Type} cannot be decoded as Int32."),
        };
    }

    public static long DecodeInt64(FieldPayload field)
    {
        return field.Type switch
        {
            PersistenceFieldType.Int32 => BitConverter.ToInt32(ReadFixed(field.Payload, 4, "Int32")),
            PersistenceFieldType.Int64 => BitConverter.ToInt64(ReadFixed(field.Payload, 8, "Int64")),
            _ => throw new InvalidDataException($"Field type {field.Type} cannot be decoded as Int64."),
        };
    }

    public static float DecodeFloat32(FieldPayload field)
    {
        return field.Type switch
        {
            PersistenceFieldType.Int32 => BitConverter.ToInt32(ReadFixed(field.Payload, 4, "Int32")),
            PersistenceFieldType.Int64 => BitConverter.ToInt64(ReadFixed(field.Payload, 8, "Int64")),
            PersistenceFieldType.Float32 => BitConverter.ToSingle(ReadFixed(field.Payload, 4, "Float32")),
            PersistenceFieldType.Float64 => checked((float)BitConverter.ToDouble(ReadFixed(field.Payload, 8, "Float64"))),
            _ => throw new InvalidDataException($"Field type {field.Type} cannot be decoded as Float32."),
        };
    }

    public static double DecodeFloat64(FieldPayload field)
    {
        return field.Type switch
        {
            PersistenceFieldType.Int32 => BitConverter.ToInt32(ReadFixed(field.Payload, 4, "Int32")),
            PersistenceFieldType.Int64 => BitConverter.ToInt64(ReadFixed(field.Payload, 8, "Int64")),
            PersistenceFieldType.Float32 => BitConverter.ToSingle(ReadFixed(field.Payload, 4, "Float32")),
            PersistenceFieldType.Float64 => BitConverter.ToDouble(ReadFixed(field.Payload, 8, "Float64")),
            _ => throw new InvalidDataException($"Field type {field.Type} cannot be decoded as Float64."),
        };
    }

    public static string DecodeString(FieldPayload field)
    {
        EnsureFieldType(field, PersistenceFieldType.String, "string");
        return Encoding.UTF8.GetString(field.Payload);
    }

    public static string DecodeEnum(FieldPayload field)
    {
        EnsureFieldType(field, PersistenceFieldType.Enum, "enum");
        return Encoding.UTF8.GetString(field.Payload);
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
        using var reader = new BinaryReader(stream, Encoding.UTF8);

        uint count;
        try
        {
            count = reader.ReadUInt32();
        }
        catch (EndOfStreamException ex)
        {
            throw new InvalidDataException("Save array payload ended unexpectedly.", ex);
        }

        var values = new List<FieldPayload>(checked((int)count));
        for (uint i = 0; i < count; i++)
        {
            try
            {
                var fieldType = (PersistenceFieldType)reader.ReadByte();
                uint payloadLen = reader.ReadUInt32();
                byte[] itemPayload = ReadExactBytes(
                    reader,
                    checked((int)payloadLen),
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
        if (field.Type != expectedType)
        {
            throw new InvalidDataException(
                $"Field encoded as {field.Type} cannot be decoded as '{targetType}'.");
        }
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
