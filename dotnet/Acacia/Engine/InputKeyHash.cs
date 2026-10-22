using System.Buffers.Binary;
using System.Numerics;
using System.Text;

namespace Acacia.Engine;

/// <summary>
/// The xxh64 (seed 0) of an input key's UTF-8 bytes: the id the input
/// generator bakes into handles and the native side derives from names.
/// Computed here because the play host does not resolve the System.IO.Hashing
/// package for the gameplay scripts.
/// </summary>
internal static class InputKeyHash
{
    private const ulong Prime1 = 11400714785074694791UL;
    private const ulong Prime2 = 14029467366897019727UL;
    private const ulong Prime3 = 1609587929392839161UL;
    private const ulong Prime4 = 9650029242287828579UL;
    private const ulong Prime5 = 2870177450012600261UL;

    internal static ulong Of(string key) => Of(Encoding.UTF8.GetBytes(key));

    internal static ulong Of(ReadOnlySpan<byte> data)
    {
        unchecked
        {
            int length = data.Length;
            int offset = 0;
            ulong hash;
            if (length >= 32)
            {
                ulong v1 = Prime1 + Prime2;
                ulong v2 = Prime2;
                ulong v3 = 0;
                ulong v4 = 0 - Prime1;
                for (; offset <= length - 32; offset += 32)
                {
                    v1 = Round(v1, Read64(data, offset));
                    v2 = Round(v2, Read64(data, offset + 8));
                    v3 = Round(v3, Read64(data, offset + 16));
                    v4 = Round(v4, Read64(data, offset + 24));
                }
                hash = BitOperations.RotateLeft(v1, 1) + BitOperations.RotateLeft(v2, 7)
                    + BitOperations.RotateLeft(v3, 12) + BitOperations.RotateLeft(v4, 18);
                hash = MergeRound(hash, v1);
                hash = MergeRound(hash, v2);
                hash = MergeRound(hash, v3);
                hash = MergeRound(hash, v4);
            }
            else
            {
                hash = Prime5;
            }

            hash += (ulong)length;
            for (; offset + 8 <= length; offset += 8)
            {
                hash ^= Round(0, Read64(data, offset));
                hash = BitOperations.RotateLeft(hash, 27) * Prime1 + Prime4;
            }
            if (offset + 4 <= length)
            {
                hash ^= BinaryPrimitives.ReadUInt32LittleEndian(data[offset..]) * Prime1;
                hash = BitOperations.RotateLeft(hash, 23) * Prime2 + Prime3;
                offset += 4;
            }
            for (; offset < length; offset++)
            {
                hash ^= data[offset] * Prime5;
                hash = BitOperations.RotateLeft(hash, 11) * Prime1;
            }

            hash ^= hash >> 33;
            hash *= Prime2;
            hash ^= hash >> 29;
            hash *= Prime3;
            hash ^= hash >> 32;
            return hash;
        }
    }

    private static ulong Read64(ReadOnlySpan<byte> data, int offset) =>
        BinaryPrimitives.ReadUInt64LittleEndian(data[offset..]);

    private static ulong Round(ulong accumulator, ulong lane)
    {
        unchecked
        {
            accumulator += lane * Prime2;
            return BitOperations.RotateLeft(accumulator, 31) * Prime1;
        }
    }

    private static ulong MergeRound(ulong hash, ulong lane)
    {
        unchecked
        {
            hash ^= Round(0, lane);
            return hash * Prime1 + Prime4;
        }
    }
}
