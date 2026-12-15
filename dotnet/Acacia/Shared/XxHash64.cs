// Pure C# implementation of xxHash64 (seed = 0).
// Matches the xxhash-rust crate's xxh64::xxh64(data, 0) output so SourceGenerator,
// Weaver, Engine, and native Rust produce identical IDs.

using System.Text;
#if !NET6_0_OR_GREATER
using System;
#endif

#if ACACIA_SOURCE_GENERATOR && !ACACIA_ENGINE_PACKAGE_FILTERED
namespace Acacia.SourceGenerator
#else
namespace Acacia.Shared
#endif
{
#if ACACIA_SOURCE_GENERATOR && !ACACIA_ENGINE_PACKAGE_FILTERED
    public static class XxHash64
#else
    internal static class XxHash64
#endif
    {
        private const ulong P1 = 0x9E3779B185EBCA87UL;
        private const ulong P2 = 0xC2B2AE3D27D4EB4FUL;
        private const ulong P3 = 0x165667B19E3779F9UL;
        private const ulong P4 = 0x85EBCA77C2B2AE63UL;
        private const ulong P5 = 0x27D4EB2F165667C5UL;

        public static ulong HashUtf8(string value)
        {
            if (value == null)
                throw new ArgumentNullException(nameof(value));
#if NETSTANDARD2_0 && !ACACIA_ENGINE_PACKAGE_FILTERED
            return Hash(Encoding.UTF8.GetBytes(value));
#else
            int byteCount = Encoding.UTF8.GetByteCount(value);
            if (byteCount <= 256)
            {
                global::System.Span<byte> buffer = stackalloc byte[byteCount];
                Encoding.UTF8.GetBytes(value, buffer);
                return Hash((global::System.ReadOnlySpan<byte>)buffer);
            }

            return Hash((global::System.ReadOnlySpan<byte>)Encoding.UTF8.GetBytes(value));
#endif
        }

#if !(NETSTANDARD2_0 && !ACACIA_ENGINE_PACKAGE_FILTERED)
        public static ulong Hash(byte[] data)
        {
            if (data == null)
                throw new ArgumentNullException(nameof(data));
            return Hash(new global::System.ReadOnlySpan<byte>(data));
        }

        public static ulong Hash(global::System.ReadOnlySpan<byte> data)
        {
#else
        public static ulong Hash(byte[] data)
        {
            if (data == null)
                throw new ArgumentNullException(nameof(data));
#endif
            int len = data.Length;
            int pos = 0;
            ulong acc;

            if (len >= 32)
            {
                ulong v1 = unchecked(0UL + P1 + P2);
                ulong v2 = P2;
                ulong v3 = 0UL;
                ulong v4 = unchecked(0UL - P1);

                do
                {
                    v1 = Round(v1, ReadU64(data, pos));
                    pos += 8;
                    v2 = Round(v2, ReadU64(data, pos));
                    pos += 8;
                    v3 = Round(v3, ReadU64(data, pos));
                    pos += 8;
                    v4 = Round(v4, ReadU64(data, pos));
                    pos += 8;
                } while (pos <= len - 32);

                acc = unchecked(Rotl(v1, 1) + Rotl(v2, 7) + Rotl(v3, 12) + Rotl(v4, 18));
                acc = MergeAcc(acc, v1);
                acc = MergeAcc(acc, v2);
                acc = MergeAcc(acc, v3);
                acc = MergeAcc(acc, v4);
            }
            else
            {
                acc = unchecked(0UL + P5);
            }

            acc = unchecked(acc + (ulong)len);

            while (pos <= len - 8)
            {
                ulong k1 = Round(0, ReadU64(data, pos));
                pos += 8;
                acc ^= k1;
                acc = unchecked(Rotl(acc, 27) * P1 + P4);
            }

            if (pos <= len - 4)
            {
                acc ^= unchecked(ReadU32(data, pos) * P1);
                pos += 4;
                acc = unchecked(Rotl(acc, 23) * P2 + P3);
            }

            while (pos < len)
            {
                acc ^= unchecked((ulong)data[pos] * P5);
                pos++;
                acc = unchecked(Rotl(acc, 11) * P1);
            }

            return Avalanche(acc);
        }

        private static ulong Round(ulong acc, ulong input)
        {
            acc = unchecked(acc + input * P2);
            acc = Rotl(acc, 31);
            return unchecked(acc * P1);
        }

        private static ulong MergeAcc(ulong acc, ulong val)
        {
            acc ^= Round(0, val);
            return unchecked(acc * P1 + P4);
        }

        private static ulong Avalanche(ulong acc)
        {
            acc ^= acc >> 33;
            acc = unchecked(acc * P2);
            acc ^= acc >> 29;
            acc = unchecked(acc * P3);
            acc ^= acc >> 32;
            return acc;
        }

        private static ulong Rotl(ulong x, int r) => (x << r) | (x >> (64 - r));

#if NETSTANDARD2_0 && !ACACIA_ENGINE_PACKAGE_FILTERED
        private static ulong ReadU64(byte[] data, int offset) =>
#else
        private static ulong ReadU64(global::System.ReadOnlySpan<byte> data, int offset) =>
#endif
            (ulong)data[offset]
            | ((ulong)data[offset + 1] << 8)
            | ((ulong)data[offset + 2] << 16)
            | ((ulong)data[offset + 3] << 24)
            | ((ulong)data[offset + 4] << 32)
            | ((ulong)data[offset + 5] << 40)
            | ((ulong)data[offset + 6] << 48)
            | ((ulong)data[offset + 7] << 56);

#if NETSTANDARD2_0 && !ACACIA_ENGINE_PACKAGE_FILTERED
        private static ulong ReadU32(byte[] data, int offset) =>
#else
        private static ulong ReadU32(global::System.ReadOnlySpan<byte> data, int offset) =>
#endif
            (ulong)data[offset]
            | ((ulong)data[offset + 1] << 8)
            | ((ulong)data[offset + 2] << 16)
            | ((ulong)data[offset + 3] << 24);
    }
}
