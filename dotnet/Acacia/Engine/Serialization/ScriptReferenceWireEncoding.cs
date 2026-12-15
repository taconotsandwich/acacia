using System.Buffers.Binary;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Text;
using Acacia.Shared;

namespace Acacia.Engine.Serialization;

internal static class ScriptReferenceWireEncoding
{
    internal const byte FixedTagF32 = ScriptFieldTagContract.F32;
    internal const byte FixedTagI32 = ScriptFieldTagContract.I32;
    internal const byte FixedTagBool = ScriptFieldTagContract.Bool;
    internal const byte FixedTagF64 = ScriptFieldTagContract.F64;
    internal const byte FixedTagI64 = ScriptFieldTagContract.I64;
    internal const byte FixedTagI16 = ScriptFieldTagContract.I16;
    internal const byte FixedTagU32 = ScriptFieldTagContract.U32;
    internal const byte FixedTagU64 = ScriptFieldTagContract.U64;
    internal const byte FixedTagVector2 = ScriptFieldTagContract.Vector2;
    internal const byte FixedTagVector3 = ScriptFieldTagContract.Vector3;
    internal const byte FixedTagVector4 = ScriptFieldTagContract.Vector4;
    internal const byte FixedTagQuaternion = ScriptFieldTagContract.Quaternion;
    internal const byte FixedTagU8 = ScriptFieldTagContract.U8;
    internal const byte DynamicTagString = ScriptFieldTagContract.String;
    internal const byte FixedTagI8 = ScriptFieldTagContract.I8;
    internal const byte FixedTagU16 = ScriptFieldTagContract.U16;
    internal const byte FixedTagChar = ScriptFieldTagContract.Char;
    internal const byte FixedTagAssetReference = ScriptFieldTagContract.AssetRef;
    internal const byte FixedTagNodeReference = ScriptFieldTagContract.WorldRef;
    internal const byte DynamicTagAggregate = ScriptFieldTagContract.Aggregate;
    internal const byte FixedTagReferenceRid = ScriptFieldTagContract.ReferenceRid;

    /// <summary>A new four-byte <c>-1</c> length prefix: the wire form of a null string or collection.</summary>
    internal static byte[] NullPayload() => [0xFF, 0xFF, 0xFF, 0xFF];

    /// <summary>
    /// Encodes a little-endian <c>Int32</c> byte length (<c>-1</c> for null) followed by the strict
    /// UTF-8 bytes. Invalid UTF-16 throws <see cref="EncoderFallbackException"/>.
    /// </summary>
    internal static byte[] EncodeNullableString(string? value)
    {
        if (value is null)
            return NullPayload();

        int byteCount = RuntimeReferenceGuards.StrictUtf8.GetByteCount(value);
        byte[] payload = new byte[checked(sizeof(int) + byteCount)];
        BinaryPrimitives.WriteInt32LittleEndian(payload, byteCount);
        RuntimeReferenceGuards.StrictUtf8.GetBytes(value, payload.AsSpan(sizeof(int)));
        return payload;
    }

    /// <summary>
    /// The byte width of a fixed-width serialized type tag. False for the string, aggregate and RID
    /// tags and for unknown tags.
    /// </summary>
    internal static bool TryGetFixedWidth(byte serializedTypeTag, out int width) =>
        ScriptFieldTagContract.TryGetWireFixedWidth(serializedTypeTag, out width);

    internal static byte[] EncodeUnmanaged<T>(T value, byte serializedTypeTag)
        where T : unmanaged
    {
        if (!BitConverter.IsLittleEndian)
        {
            throw new PlatformNotSupportedException(
                "Acacia reference payload capture requires a little-endian target."
            );
        }
        if (serializedTypeTag is DynamicTagString or DynamicTagAggregate or FixedTagReferenceRid)
        {
            throw new InvalidOperationException(
                $"Serialized type tag {serializedTypeTag} requires its dedicated reference payload writer."
            );
        }

        if (!TryGetFixedWidth(serializedTypeTag, out int expectedWidth))
        {
            throw new ArgumentOutOfRangeException(
                nameof(serializedTypeTag),
                $"Serialized type tag {serializedTypeTag} is not a supported unmanaged tag."
            );
        }
        int actualWidth = Unsafe.SizeOf<T>();
        if (actualWidth != expectedWidth)
        {
            throw new InvalidOperationException(
                $"Managed value width {actualWidth} does not match serialized type tag {serializedTypeTag} width "
                    + $"{expectedWidth}."
            );
        }

        var bytes = new byte[actualWidth];
        MemoryMarshal.Write(bytes.AsSpan(), in value);
        return bytes;
    }

    internal sealed class ByteArrayComparer : IComparer<byte[]>
    {
        internal static ByteArrayComparer Instance { get; } = new();

        public int Compare(byte[]? left, byte[]? right)
        {
            if (ReferenceEquals(left, right))
                return 0;
            if (left is null)
                return -1;
            if (right is null)
                return 1;
            return left.AsSpan().SequenceCompareTo(right);
        }
    }
}
