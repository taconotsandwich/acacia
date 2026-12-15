// Postcard-compatible writer / reader for the C# networking layer.
//
// Used by NetworkRegistration.g.cs (emitted by NetworkingGenerator) to produce
// byte-identical payload bytes to Rust's postcard serializer: unsigned LEB128
// integers and lengths, zigzagged signed integers, fixed little-endian floats,
// and varint enum discriminants.
//
// The supported type-set is intentionally narrow -- the simple types the
// W4c source generator emits for typed messages: integers (u8..u64, i8..i64),
// floats (f32, f64), bool, string, byte[]/T[], structs (in-order field
// concatenation, no length prefix), enums (varint discriminant + payload),
// Option<T> (1-byte tag + inline payload).
//
// Anything richer (HashMap, BTreeMap, fixed arrays, etc.) is intentionally
// out of scope for W4c; the generator emits a clear compile-time diagnostic
// when it encounters a field type it can't serialise.

using System.Buffers.Binary;

namespace Acacia.Engine.Networking
{
    /// <summary>
    /// Incremental postcard-compatible writer for the supported primitive set.
    /// </summary>
    public ref partial struct PostcardWriter
    {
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
