// The wire forms of the engine and framework value types messages and RPCs
// send, each defined once here and mirrored by a Rust type (the fixtures in
// testdata/serialization/net/engine_references.bin and value_types.bin pin
// both sides):
//
// - Entity: Option<NetworkEntityId>. None (0x00) for no entity or a dead
//   one; Some (0x01) then the varint network id of a replicated entity.
// - Guid: uuid::Uuid, 16 big-endian bytes behind their varint length (0x10).
// - AssetId, which AssetRef<T> wraps: acacia_core::AssetId, a Guid on the
//   wire. The empty id is the nil UUID.
// - Color: four little-endian f32s, R, G, B then A, as [f32; 4].
// - Color32: four bytes, R, G, B then A, as [u8; 4].
// - Vector2Int and Vector3Int: zigzag varint i32s, as [i32; 2] and [i32; 3].
// - Rect: X, Y, Width then Height as f32s, as [f32; 4].
// - RectInt: X, Y, Width then Height as i32s, as [i32; 4].
// - Matrix4x4: its sixteen f32s row by row, M11 to M44, as [f32; 16].

using System.Buffers.Binary;
using System.ComponentModel;
using System.Numerics;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Networking;
using Acacia.Engine.Serialization;

namespace Acacia.Engine.CompilerServices
{
    [EditorBrowsable(EditorBrowsableState.Never)]
    [NoRustTwin("Generated or woven code calls this; Rust has no generator or weaver.")]
    public ref partial struct PostcardWriter
    {
        private const int UuidBytes = 16;

        /// <summary>Writes an entity as the network id of its replicated identity.</summary>
        public void WriteEntity(Entity value) => WriteNetworkEntityId(Network.NetworkIdOf(value));

        /// <summary>Writes a network id as <c>Option&lt;NetworkEntityId&gt;</c>: 0 is None.</summary>
        internal void WriteNetworkEntityId(ulong networkId)
        {
            WriteOptionTag(networkId != 0);
            if (networkId != 0)
                WriteU64(networkId);
        }

        /// <summary>Writes a Guid as a 16-byte big-endian UUID.</summary>
        public void WriteGuid(Guid value)
        {
            WriteSeqLen(UuidBytes);
            EnsureCapacity(UuidBytes);
            UuidConvert.ToBigEndian(value, _buffer.AsSpan(_position, UuidBytes));
            _position += UuidBytes;
        }

        /// <summary>Writes an asset id as its UUID.</summary>
        public void WriteAssetId(AssetId value) => WriteGuid(value.Value);

        /// <summary>Writes a color as four f32s, R, G, B then A.</summary>
        public void WriteColor(Color value)
        {
            WriteF32(value.R);
            WriteF32(value.G);
            WriteF32(value.B);
            WriteF32(value.A);
        }

        /// <summary>Writes a color as four bytes, R, G, B then A.</summary>
        public void WriteColor32(Color32 value)
        {
            WriteU8(value.R);
            WriteU8(value.G);
            WriteU8(value.B);
            WriteU8(value.A);
        }

        public void WriteVector2Int(Vector2Int value)
        {
            WriteI32(value.X);
            WriteI32(value.Y);
        }

        public void WriteVector3Int(Vector3Int value)
        {
            WriteI32(value.X);
            WriteI32(value.Y);
            WriteI32(value.Z);
        }

        /// <summary>Writes a rectangle as X, Y, Width then Height.</summary>
        public void WriteRect(Rect value)
        {
            WriteF32(value.X);
            WriteF32(value.Y);
            WriteF32(value.Width);
            WriteF32(value.Height);
        }

        /// <summary>Writes a rectangle of cells as X, Y, Width then Height.</summary>
        public void WriteRectInt(RectInt value)
        {
            WriteI32(value.Position.X);
            WriteI32(value.Position.Y);
            WriteI32(value.Size.X);
            WriteI32(value.Size.Y);
        }

        /// <summary>Writes a matrix row by row, M11 to M44.</summary>
        public void WriteMatrix4x4(Matrix4x4 value)
        {
            for (int row = 0; row < 4; row++)
            {
                for (int column = 0; column < 4; column++)
                    WriteF32(value[row, column]);
            }
        }

        // Postcard-compatible writer / reader for the C# networking layer.
        // Used by NetworkRegistration.g.cs (emitted by NetworkingGenerator) to produce
        // byte-identical payload bytes to Rust's postcard serializer: unsigned LEB128
        // integers and lengths, zigzagged signed integers, fixed little-endian floats,
        // and varint enum discriminants.
        // The supported type-set is intentionally narrow -- the simple types the
        // source generator emits for typed messages: integers (u8..u64, i8..i64),
        // floats (f32, f64), bool, string, byte[]/T[], structs (in-order field
        // concatenation, no length prefix), enums (varint discriminant + payload),
        // Option<T> (1-byte tag + inline payload).
        // Anything richer (HashMap, BTreeMap, fixed arrays, etc.) is intentionally
        // out of scope; the generator emits a clear compile-time diagnostic
        // when it encounters a field type it can't serialise.
        // Incremental postcard-compatible writer for the supported primitive set.
        private byte[] _buffer;
        private int _position;
        private int _depth;

        public PostcardWriter(int initialCapacity)
        {
            _buffer = new byte[initialCapacity > 0 ? initialCapacity : 16];
            _position = 0;
            _depth = 0;
        }

        /// <summary>
        /// Enters one level of a struct that holds its own type, which generated
        /// codecs call before its fields. A value nested deeper than
        /// <see cref="PostcardReader.MaxRecursionDepth"/> levels, such as a list
        /// that holds the struct it belongs to, throws instead of overflowing the stack.
        /// </summary>
        public void EnterRecursive(string typeName)
        {
            if (++_depth > PostcardReader.MaxRecursionDepth)
                throw new InvalidOperationException(
                    "PostcardWriter: '"
                        + typeName
                        + "' nests deeper than "
                        + PostcardReader.MaxRecursionDepth
                        + " levels; a value that contains itself cannot be sent"
                );
        }

        /// <summary>Leaves the level <see cref="EnterRecursive"/> entered.</summary>
        public void ExitRecursive() => _depth--;

        public int Length => _position;

        private void EnsureCapacity(int additional)
        {
            int required = _position + additional;
            if (required <= _buffer.Length)
                return;
            int next = _buffer.Length;
            while (next < required)
                next *= 2;
            byte[] grown = new byte[next];
            Buffer.BlockCopy(_buffer, 0, grown, 0, _position);
            _buffer = grown;
        }

        public byte[] ToArray()
        {
            byte[] result = new byte[_position];
            Buffer.BlockCopy(_buffer, 0, result, 0, _position);
            return result;
        }

        public ReadOnlySpan<byte> AsSpan() => new ReadOnlySpan<byte>(_buffer, 0, _position);

        public void WriteU8(byte value)
        {
            EnsureCapacity(1);
            _buffer[_position++] = value;
        }

        public void WriteI8(sbyte value) => WriteU8((byte)value);

        public void WriteBool(bool value) => WriteU8(value ? (byte)1 : (byte)0);

        private void WriteVarUInt(ulong value)
        {
            while (value >= 0x80)
            {
                WriteU8((byte)((value & 0x7F) | 0x80));
                value >>= 7;
            }
            WriteU8((byte)value);
        }

        public void WriteU16(ushort value) => WriteVarUInt(value);

        public void WriteI16(short value)
        {
            ushort zigzagged = unchecked((ushort)((value << 1) ^ (value >> 15)));
            WriteU16(zigzagged);
        }

        public void WriteU32(uint value) => WriteVarUInt(value);

        public void WriteI32(int value)
        {
            uint zigzagged = unchecked((uint)((value << 1) ^ (value >> 31)));
            WriteU32(zigzagged);
        }

        public void WriteU64(ulong value) => WriteVarUInt(value);

        public void WriteI64(long value)
        {
            ulong zigzagged = unchecked((ulong)((value << 1) ^ (value >> 63)));
            WriteU64(zigzagged);
        }

        public void WriteF32(float value)
        {
            int bits = BitConverter.SingleToInt32Bits(value);
            EnsureCapacity(4);
            BinaryPrimitives.WriteInt32LittleEndian(_buffer.AsSpan(_position, 4), bits);
            _position += 4;
        }

        public void WriteF64(double value)
        {
            long bits = BitConverter.DoubleToInt64Bits(value);
            EnsureCapacity(8);
            BinaryPrimitives.WriteInt64LittleEndian(_buffer.AsSpan(_position, 8), bits);
            _position += 8;
        }

        /// <summary>
        /// Writes a postcard string: varint byte length + UTF-8 bytes.
        /// </summary>
        public void WriteString(string value)
        {
            ArgumentNullException.ThrowIfNull(value);
            int byteCount = RuntimeReferenceGuards.StrictUtf8.GetByteCount(value);
            WriteU64((ulong)byteCount);
            EnsureCapacity(byteCount);
            RuntimeReferenceGuards.StrictUtf8.GetBytes(value, 0, value.Length, _buffer, _position);
            _position += byteCount;
        }

        /// <summary>
        /// Writes a raw byte sequence (no length prefix). Use
        /// <see cref="WriteByteSlice"/> for a Vec&lt;u8&gt;.
        /// </summary>
        public void WriteRaw(ReadOnlySpan<byte> bytes)
        {
            EnsureCapacity(bytes.Length);
            bytes.CopyTo(_buffer.AsSpan(_position, bytes.Length));
            _position += bytes.Length;
        }

        /// <summary>
        /// Writes a byte slice as postcard serialises <c>Vec&lt;u8&gt;</c>:
        /// varint length + the bytes.
        /// </summary>
        public void WriteByteSlice(ReadOnlySpan<byte> bytes)
        {
            WriteU64((ulong)bytes.Length);
            WriteRaw(bytes);
        }

        /// <summary>
        /// Writes the varint length prefix for a sequence (Vec&lt;T&gt;, etc).
        /// The caller is responsible for writing the elements in order.
        /// </summary>
        public void WriteSeqLen(int length)
        {
            if (length < 0)
                throw new ArgumentOutOfRangeException(nameof(length), length, "Sequence length cannot be negative.");
            WriteU64((ulong)length);
        }

        /// <summary>
        /// Writes a postcard <c>Option&lt;T&gt;</c> tag (0 = None, 1 = Some).
        /// </summary>
        public void WriteOptionTag(bool isSome) => WriteU8(isSome ? (byte)1 : (byte)0);

        /// <summary>
        /// Writes a postcard enum discriminant as a varint u32.
        /// </summary>
        public void WriteEnumDiscriminant(uint discriminant) => WriteU32(discriminant);
    }
}
