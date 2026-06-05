// Bincode-1.3-compatible writer / reader for the C# networking layer.
//
// Used by NetworkRegistration.g.cs (emitted by NetworkingGenerator) to produce
// byte-identical wire bytes to what Rust's bincode::serialize / deserialize
// produces with the crate's default configuration (1.3.x): little-endian
// fixed-width integers, u64-LE length prefixes for variable-length sequences,
// fixed-width u32-LE enum discriminants, no compact varints, no byte-order
// swapping.
//
// The supported type-set is intentionally narrow -- the simple types the
// W4c source generator emits for typed messages: integers (u8..u64, i8..i64),
// floats (f32, f64), bool, string, byte[]/T[], structs (in-order field
// concatenation, no length prefix), enums (u32-LE discriminant + payload),
// Option<T> (1-byte tag + inline payload).
//
// Anything richer (HashMap, BTreeMap, fixed arrays, etc.) is intentionally
// out of scope for W4c; the generator emits a clear compile-time diagnostic
// when it encounters a field type it can't serialise.

using System;
using System.Buffers.Binary;

namespace Acacia.Engine
{
    /// <summary>
    /// Incremental bincode-1.3-compatible writer. Produces the same byte
    /// sequence as Rust's <c>bincode::serialize</c> for the supported
    /// primitive set.
    /// </summary>
    public ref struct BincodeWriter
    {
        private byte[] _buffer;
        private int _position;

        public BincodeWriter(int initialCapacity)
        {
            _buffer = new byte[initialCapacity > 0 ? initialCapacity : 16];
            _position = 0;
        }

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

        public void WriteU16(ushort value)
        {
            EnsureCapacity(2);
            BinaryPrimitives.WriteUInt16LittleEndian(_buffer.AsSpan(_position, 2), value);
            _position += 2;
        }

        public void WriteI16(short value)
        {
            EnsureCapacity(2);
            BinaryPrimitives.WriteInt16LittleEndian(_buffer.AsSpan(_position, 2), value);
            _position += 2;
        }

        public void WriteU32(uint value)
        {
            EnsureCapacity(4);
            BinaryPrimitives.WriteUInt32LittleEndian(_buffer.AsSpan(_position, 4), value);
            _position += 4;
        }

        public void WriteI32(int value)
        {
            EnsureCapacity(4);
            BinaryPrimitives.WriteInt32LittleEndian(_buffer.AsSpan(_position, 4), value);
            _position += 4;
        }

        public void WriteU64(ulong value)
        {
            EnsureCapacity(8);
            BinaryPrimitives.WriteUInt64LittleEndian(_buffer.AsSpan(_position, 8), value);
            _position += 8;
        }

        public void WriteI64(long value)
        {
            EnsureCapacity(8);
            BinaryPrimitives.WriteInt64LittleEndian(_buffer.AsSpan(_position, 8), value);
            _position += 8;
        }

        public void WriteF32(float value)
        {
            uint bits = (uint)BitConverter.SingleToInt32Bits(value);
            WriteU32(bits);
        }

        public void WriteF64(double value)
        {
            ulong bits = (ulong)BitConverter.DoubleToInt64Bits(value);
            WriteU64(bits);
        }

        /// <summary>
        /// Writes a bincode string: u64-LE length prefix + UTF-8 bytes.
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
        /// Writes a byte slice as bincode would serialise <c>Vec&lt;u8&gt;</c>:
        /// u64-LE length prefix + the bytes.
        /// </summary>
        public void WriteByteSlice(ReadOnlySpan<byte> bytes)
        {
            WriteU64((ulong)bytes.Length);
            WriteRaw(bytes);
        }

        /// <summary>
        /// Writes the u64-LE length prefix for a sequence (Vec&lt;T&gt;, etc).
        /// The caller is responsible for writing the elements in order.
        /// </summary>
        public void WriteSeqLen(int length)
        {
            if (length < 0)
                throw new ArgumentOutOfRangeException(nameof(length), length, "Sequence length cannot be negative.");
            WriteU64((ulong)length);
        }

        /// <summary>
        /// Writes a bincode <c>Option&lt;T&gt;</c> tag (0 = None, 1 = Some).
        /// </summary>
        public void WriteOptionTag(bool isSome) => WriteU8(isSome ? (byte)1 : (byte)0);

        /// <summary>
        /// Writes a bincode enum discriminant (u32-LE in default config).
        /// </summary>
        public void WriteEnumDiscriminant(uint discriminant) => WriteU32(discriminant);
    }

    /// <summary>
    /// Incremental bincode-1.3-compatible reader. Consumes the same byte
    /// sequence as Rust's <c>bincode::deserialize</c> for the supported
    /// primitive set.
    /// </summary>
    public ref struct BincodeReader
    {
        private readonly ReadOnlySpan<byte> _buffer;
        private int _position;

        public BincodeReader(ReadOnlySpan<byte> buffer)
        {
            _buffer = buffer;
            _position = 0;
        }

        public int Position => _position;
        public int Remaining => _buffer.Length - _position;
        public bool IsExhausted => _position >= _buffer.Length;

        private void RequireRemaining(int count)
        {
            if (Remaining < count)
                throw new InvalidOperationException(
                    "BincodeReader: short buffer, needed " + count + " bytes, have " + Remaining);
        }

        public byte ReadU8()
        {
            RequireRemaining(1);
            return _buffer[_position++];
        }

        public sbyte ReadI8() => (sbyte)ReadU8();

        public bool ReadBool()
        {
            byte b = ReadU8();
            if (b > 1)
                throw new InvalidOperationException("BincodeReader: invalid bool byte " + b);
            return b == 1;
        }

        public ushort ReadU16()
        {
            RequireRemaining(2);
            ushort value = BinaryPrimitives.ReadUInt16LittleEndian(_buffer.Slice(_position, 2));
            _position += 2;
            return value;
        }

        public short ReadI16()
        {
            RequireRemaining(2);
            short value = BinaryPrimitives.ReadInt16LittleEndian(_buffer.Slice(_position, 2));
            _position += 2;
            return value;
        }

        public uint ReadU32()
        {
            RequireRemaining(4);
            uint value = BinaryPrimitives.ReadUInt32LittleEndian(_buffer.Slice(_position, 4));
            _position += 4;
            return value;
        }

        public int ReadI32()
        {
            RequireRemaining(4);
            int value = BinaryPrimitives.ReadInt32LittleEndian(_buffer.Slice(_position, 4));
            _position += 4;
            return value;
        }

        public ulong ReadU64()
        {
            RequireRemaining(8);
            ulong value = BinaryPrimitives.ReadUInt64LittleEndian(_buffer.Slice(_position, 8));
            _position += 8;
            return value;
        }

        public long ReadI64()
        {
            RequireRemaining(8);
            long value = BinaryPrimitives.ReadInt64LittleEndian(_buffer.Slice(_position, 8));
            _position += 8;
            return value;
        }

        public float ReadF32()
        {
            uint bits = ReadU32();
            return BitConverter.Int32BitsToSingle((int)bits);
        }

        public double ReadF64()
        {
            ulong bits = ReadU64();
            return BitConverter.Int64BitsToDouble((long)bits);
        }

        public string ReadString()
        {
            ulong length = ReadU64();
            if (length > int.MaxValue)
                throw new InvalidOperationException(
                    "BincodeReader: string length overflows int: " + length);
            int byteLen = (int)length;
            RequireRemaining(byteLen);
            string value = RuntimeReferenceGuards.StrictUtf8.GetString(_buffer.Slice(_position, byteLen));
            _position += byteLen;
            return value;
        }

        public byte[] ReadByteSlice()
        {
            ulong length = ReadU64();
            if (length > int.MaxValue)
                throw new InvalidOperationException(
                    "BincodeReader: byte-slice length overflows int: " + length);
            int byteLen = (int)length;
            RequireRemaining(byteLen);
            byte[] value = new byte[byteLen];
            _buffer.Slice(_position, byteLen).CopyTo(value);
            _position += byteLen;
            return value;
        }

        /// <summary>
        /// Reads the u64-LE length prefix for a Vec&lt;T&gt;. The caller then
        /// reads that many elements in order.
        /// </summary>
        public int ReadSeqLen()
        {
            ulong length = ReadU64();
            if (length > int.MaxValue)
                throw new InvalidOperationException(
                    "BincodeReader: sequence length overflows int: " + length);
            return (int)length;
        }

        /// <summary>
        /// Reads the bincode <c>Option&lt;T&gt;</c> tag (0 = None, 1 = Some).
        /// </summary>
        public bool ReadOptionTag()
        {
            byte tag = ReadU8();
            if (tag > 1)
                throw new InvalidOperationException(
                    "BincodeReader: invalid Option tag " + tag);
            return tag == 1;
        }

        /// <summary>
        /// Reads a bincode enum discriminant (u32-LE in default config).
        /// </summary>
        public uint ReadEnumDiscriminant() => ReadU32();
    }
}
