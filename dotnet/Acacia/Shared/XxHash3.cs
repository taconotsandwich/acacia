// Pure C# implementation of XXH3-64 with seed = 0 and the default secret.
// Output is byte-identical to xxhash-rust's xxh3::xxh3_64(data), which is what
// the Rust acacia-net derive uses to compute MessageTypeId at proc-macro time.
//
// Reference: github.com/Cyan4973/xxHash, file xxh3.h (algorithm) and the
// XXH3_kSecret constant. The 192-byte default secret is reproduced verbatim.
//
// The C# Engine project would normally lean on System.IO.Hashing.XxHash3,
// but the source generator targets netstandard2.0 where that type is not
// available, and we need the hash at *generation time*. Implementing the
// algorithm in pure C# keeps the generator self-contained.

namespace Acacia.Shared
{
#if ACACIA_SOURCE_GENERATOR
    public static class XxHash3
#else
    internal static class XxHash3
#endif
    {
        private const ulong Prime32_1 = 0x9E3779B1UL;
        private const ulong Prime32_2 = 0x85EBCA77UL;
        private const ulong Prime32_3 = 0xC2B2AE3DUL;
        private const ulong Prime64_1 = 0x9E3779B185EBCA87UL;
        private const ulong Prime64_2 = 0xC2B2AE3D27D4EB4FUL;
        private const ulong Prime64_3 = 0x165667B19E3779F9UL;
        private const ulong Prime64_4 = 0x85EBCA77C2B2AE63UL;
        private const ulong Prime64_5 = 0x27D4EB2F165667C5UL;

        private const int SecretDefaultSize = 192;
        private const int SecretSizeMin = 136;
        private const int StripeLen = 64;
        private const int SecretConsumeRate = 8;
        private const int AccNb = 8;
        private const int SecretMergeAccsStart = 11;
        private const int SecretLastAccStart = 7;
        private const int MidsizeMax = 240;
        private const int MidsizeStartOffset = 3;
        private const int MidsizeLastOffset = 17;

        private static readonly byte[] DefaultSecret = new byte[SecretDefaultSize]
        {
            0xb8,
            0xfe,
            0x6c,
            0x39,
            0x23,
            0xa4,
            0x4b,
            0xbe,
            0x7c,
            0x01,
            0x81,
            0x2c,
            0xf7,
            0x21,
            0xad,
            0x1c,
            0xde,
            0xd4,
            0x6d,
            0xe9,
            0x83,
            0x90,
            0x97,
            0xdb,
            0x72,
            0x40,
            0xa4,
            0xa4,
            0xb7,
            0xb3,
            0x67,
            0x1f,
            0xcb,
            0x79,
            0xe6,
            0x4e,
            0xcc,
            0xc0,
            0xe5,
            0x78,
            0x82,
            0x5a,
            0xd0,
            0x7d,
            0xcc,
            0xff,
            0x72,
            0x21,
            0xb8,
            0x08,
            0x46,
            0x74,
            0xf7,
            0x43,
            0x24,
            0x8e,
            0xe0,
            0x35,
            0x90,
            0xe6,
            0x81,
            0x3a,
            0x26,
            0x4c,
            0x3c,
            0x28,
            0x52,
            0xbb,
            0x91,
            0xc3,
            0x00,
            0xcb,
            0x88,
            0xd0,
            0x65,
            0x8b,
            0x1b,
            0x53,
            0x2e,
            0xa3,
            0x71,
            0x64,
            0x48,
            0x97,
            0xa2,
            0x0d,
            0xf9,
            0x4e,
            0x38,
            0x19,
            0xef,
            0x46,
            0xa9,
            0xde,
            0xac,
            0xd8,
            0xa8,
            0xfa,
            0x76,
            0x3f,
            0xe3,
            0x9c,
            0x34,
            0x3f,
            0xf9,
            0xdc,
            0xbb,
            0xc7,
            0xc7,
            0x0b,
            0x4f,
            0x1d,
            0x8a,
            0x51,
            0xe0,
            0x4b,
            0xcd,
            0xb4,
            0x59,
            0x31,
            0xc8,
            0x9f,
            0x7e,
            0xc9,
            0xd9,
            0x78,
            0x73,
            0x64,
            0xea,
            0xc5,
            0xac,
            0x83,
            0x34,
            0xd3,
            0xeb,
            0xc3,
            0xc5,
            0x81,
            0xa0,
            0xff,
            0xfa,
            0x13,
            0x63,
            0xeb,
            0x17,
            0x0d,
            0xdd,
            0x51,
            0xb7,
            0xf0,
            0xda,
            0x49,
            0xd3,
            0x16,
            0x55,
            0x26,
            0x29,
            0xd4,
            0x68,
            0x9e,
            0x2b,
            0x16,
            0xbe,
            0x58,
            0x7d,
            0x47,
            0xa1,
            0xfc,
            0x8f,
            0xf8,
            0xb8,
            0xd1,
            0x7a,
            0xd0,
            0x31,
            0xce,
            0x45,
            0xcb,
            0x3a,
            0x8f,
            0x95,
            0x16,
            0x04,
            0x28,
            0xaf,
            0xd7,
            0xfb,
            0xca,
            0xbb,
            0x4b,
            0x40,
            0x7e,
        };

        public static ulong Hash(byte[] data)
        {
            return Hash(data, 0, data.Length, 0UL);
        }

        public static ulong Hash(byte[] data, int offset, int length, ulong seed)
        {
            if (length <= 16)
                return Len0To16(data, offset, length, DefaultSecret, seed);
            if (length <= 128)
                return Len17To128(data, offset, length, DefaultSecret, seed);
            if (length <= MidsizeMax)
                return Len129To240(data, offset, length, DefaultSecret, seed);
            return HashLong(data, offset, length, seed);
        }

        private static ulong ReadU32(byte[] data, int offset)
        {
            return (ulong)data[offset]
                | ((ulong)data[offset + 1] << 8)
                | ((ulong)data[offset + 2] << 16)
                | ((ulong)data[offset + 3] << 24);
        }

        private static ulong ReadU64(byte[] data, int offset)
        {
            return (ulong)data[offset]
                | ((ulong)data[offset + 1] << 8)
                | ((ulong)data[offset + 2] << 16)
                | ((ulong)data[offset + 3] << 24)
                | ((ulong)data[offset + 4] << 32)
                | ((ulong)data[offset + 5] << 40)
                | ((ulong)data[offset + 6] << 48)
                | ((ulong)data[offset + 7] << 56);
        }

        private static ulong Rotl64(ulong x, int r)
        {
            return (x << r) | (x >> (64 - r));
        }

        private static ulong XorShift64(ulong x, int shift)
        {
            return x ^ (x >> shift);
        }

        private static ulong Mul128Fold64(ulong a, ulong b)
        {
            ulong aLow = a & 0xFFFFFFFFUL;
            ulong aHigh = a >> 32;
            ulong bLow = b & 0xFFFFFFFFUL;
            ulong bHigh = b >> 32;
            ulong ll = aLow * bLow;
            ulong lh = aLow * bHigh;
            ulong hl = aHigh * bLow;
            ulong hh = aHigh * bHigh;
            ulong mid = (ll >> 32) + (lh & 0xFFFFFFFFUL) + (hl & 0xFFFFFFFFUL);
            ulong low = (ll & 0xFFFFFFFFUL) | (mid << 32);
            ulong high = hh + (lh >> 32) + (hl >> 32) + (mid >> 32);
            return low ^ high;
        }

        private static ulong Avalanche(ulong h)
        {
            h = XorShift64(h, 37);
            h = unchecked(h * 0x165667919E3779F9UL);
            h = XorShift64(h, 32);
            return h;
        }

        private static ulong RrmxmxAvalanche(ulong h, ulong length)
        {
            h ^= Rotl64(h, 49) ^ Rotl64(h, 24);
            h = unchecked(h * 0x9FB21C651E98DF25UL);
            h ^= (h >> 35) + length;
            h = unchecked(h * 0x9FB21C651E98DF25UL);
            h = XorShift64(h, 28);
            return h;
        }

        private static ulong Avalanche3(ulong h)
        {
            h = XorShift64(h, 33);
            h = unchecked(h * Prime64_2);
            h = XorShift64(h, 29);
            h = unchecked(h * Prime64_3);
            h = XorShift64(h, 32);
            return h;
        }

        private static ulong Mix16B(byte[] data, int dataOff, byte[] secret, int secretOff, ulong seed)
        {
            ulong inputLo = ReadU64(data, dataOff);
            ulong inputHi = ReadU64(data, dataOff + 8);
            return Mul128Fold64(
                inputLo ^ (ReadU64(secret, secretOff) + seed),
                inputHi ^ (ReadU64(secret, secretOff + 8) - seed)
            );
        }

        private static ulong Len1To3(byte[] data, int offset, int length, byte[] secret, ulong seed)
        {
            byte c1 = data[offset];
            byte c2 = data[offset + (length >> 1)];
            byte c3 = data[offset + length - 1];
            uint combined = ((uint)c1 << 16) | ((uint)c2 << 24) | (uint)c3 | ((uint)length << 8);
            ulong bitflip = (ReadU32(secret, 0) ^ ReadU32(secret, 4)) + seed;
            ulong keyed = (ulong)combined ^ bitflip;
            return Avalanche3(keyed);
        }

        private static ulong Len4To8(byte[] data, int offset, int length, byte[] secret, ulong seed)
        {
            seed ^= (ulong)((uint)ByteSwap32((uint)seed)) << 32;
            uint input1 = (uint)ReadU32(data, offset);
            uint input2 = (uint)ReadU32(data, offset + length - 4);
            ulong bitflip = (ReadU64(secret, 8) ^ ReadU64(secret, 16)) - seed;
            ulong input64 = (ulong)input2 + ((ulong)input1 << 32);
            ulong keyed = input64 ^ bitflip;
            return RrmxmxAvalanche(keyed, (ulong)length);
        }

        private static ulong Len9To16(byte[] data, int offset, int length, byte[] secret, ulong seed)
        {
            ulong bitflip1 = (ReadU64(secret, 24) ^ ReadU64(secret, 32)) + seed;
            ulong bitflip2 = (ReadU64(secret, 40) ^ ReadU64(secret, 48)) - seed;
            ulong inputLo = ReadU64(data, offset) ^ bitflip1;
            ulong inputHi = ReadU64(data, offset + length - 8) ^ bitflip2;
            ulong acc = (ulong)length + ByteSwap64(inputLo) + inputHi + Mul128Fold64(inputLo, inputHi);
            return Avalanche(acc);
        }

        private static ulong Len0To16(byte[] data, int offset, int length, byte[] secret, ulong seed)
        {
            if (length > 8)
                return Len9To16(data, offset, length, secret, seed);
            if (length >= 4)
                return Len4To8(data, offset, length, secret, seed);
            if (length > 0)
                return Len1To3(data, offset, length, secret, seed);
            return Avalanche64(seed ^ (ReadU64(secret, 56) ^ ReadU64(secret, 64)));
        }

        private static ulong Avalanche64(ulong h)
        {
            return Avalanche3(h);
        }

        private static ulong Len17To128(byte[] data, int offset, int length, byte[] secret, ulong seed)
        {
            ulong acc = (ulong)length * Prime64_1;
            if (length > 32)
            {
                if (length > 64)
                {
                    if (length > 96)
                    {
                        acc += Mix16B(data, offset + 48, secret, 96, seed);
                        acc += Mix16B(data, offset + length - 64, secret, 112, seed);
                    }
                    acc += Mix16B(data, offset + 32, secret, 64, seed);
                    acc += Mix16B(data, offset + length - 48, secret, 80, seed);
                }
                acc += Mix16B(data, offset + 16, secret, 32, seed);
                acc += Mix16B(data, offset + length - 32, secret, 48, seed);
            }
            acc += Mix16B(data, offset, secret, 0, seed);
            acc += Mix16B(data, offset + length - 16, secret, 16, seed);
            return Avalanche(acc);
        }

        private static ulong Len129To240(byte[] data, int offset, int length, byte[] secret, ulong seed)
        {
            ulong acc = (ulong)length * Prime64_1;
            int nbRounds = length / 16;
            for (int i = 0; i < 8; i++)
            {
                acc += Mix16B(data, offset + 16 * i, secret, 16 * i, seed);
            }
            acc = Avalanche(acc);
            for (int i = 8; i < nbRounds; i++)
            {
                acc += Mix16B(data, offset + 16 * i, secret, 16 * (i - 8) + MidsizeStartOffset, seed);
            }
            acc += Mix16B(data, offset + length - 16, secret, SecretSizeMin - MidsizeLastOffset, seed);
            return Avalanche(acc);
        }

        // Long-input pathway.
        private static ulong HashLong(byte[] data, int offset, int length, ulong seed)
        {
            byte[] secret = DefaultSecret;
            byte[] localSecret = secret;
            if (seed != 0)
            {
                localSecret = new byte[SecretDefaultSize];
                InitCustomSecret(localSecret, seed);
            }

            ulong[] acc = new ulong[AccNb]
            {
                Prime32_3,
                Prime64_1,
                Prime64_2,
                Prime64_3,
                Prime64_4,
                Prime32_2,
                Prime64_5,
                Prime32_1,
            };

            HashLongInternal(acc, data, offset, length, localSecret);

            return MergeAccs(acc, localSecret, SecretMergeAccsStart, (ulong)length * Prime64_1);
        }

        private static void InitCustomSecret(byte[] customSecret, ulong seed)
        {
            int nbRounds = SecretDefaultSize / 16;
            for (int i = 0; i < nbRounds; i++)
            {
                ulong lo = ReadU64(DefaultSecret, 16 * i) + seed;
                ulong hi = ReadU64(DefaultSecret, 16 * i + 8) - seed;
                WriteU64(customSecret, 16 * i, lo);
                WriteU64(customSecret, 16 * i + 8, hi);
            }
        }

        private static void WriteU64(byte[] dst, int offset, ulong value)
        {
            dst[offset] = (byte)value;
            dst[offset + 1] = (byte)(value >> 8);
            dst[offset + 2] = (byte)(value >> 16);
            dst[offset + 3] = (byte)(value >> 24);
            dst[offset + 4] = (byte)(value >> 32);
            dst[offset + 5] = (byte)(value >> 40);
            dst[offset + 6] = (byte)(value >> 48);
            dst[offset + 7] = (byte)(value >> 56);
        }

        private static void HashLongInternal(ulong[] acc, byte[] data, int dataOffset, int length, byte[] secret)
        {
            int nbStripesPerBlock = (secret.Length - StripeLen) / SecretConsumeRate;
            int blockLen = StripeLen * nbStripesPerBlock;
            int nbBlocks = (length - 1) / blockLen;

            for (int n = 0; n < nbBlocks; n++)
            {
                Accumulate(acc, data, dataOffset + n * blockLen, secret, nbStripesPerBlock);
                ScrambleAcc(acc, secret, secret.Length - StripeLen);
            }

            int nbStripes = ((length - 1) - blockLen * nbBlocks) / StripeLen;
            Accumulate(acc, data, dataOffset + nbBlocks * blockLen, secret, nbStripes);

            // last stripe
            int lastStripeStart = dataOffset + length - StripeLen;
            Accumulate512(acc, data, lastStripeStart, secret, secret.Length - StripeLen - SecretLastAccStart);
        }

        private static void Accumulate(ulong[] acc, byte[] data, int dataOffset, byte[] secret, int nbStripes)
        {
            for (int n = 0; n < nbStripes; n++)
            {
                Accumulate512(acc, data, dataOffset + n * StripeLen, secret, n * SecretConsumeRate);
            }
        }

        private static void Accumulate512(ulong[] acc, byte[] data, int dataOffset, byte[] secret, int secretOffset)
        {
            for (int i = 0; i < AccNb; i++)
            {
                ulong dataVal = ReadU64(data, dataOffset + 8 * i);
                ulong dataKey = dataVal ^ ReadU64(secret, secretOffset + 8 * i);
                acc[i ^ 1] += dataVal;
                acc[i] += (dataKey & 0xFFFFFFFFUL) * (dataKey >> 32);
            }
        }

        private static void ScrambleAcc(ulong[] acc, byte[] secret, int secretOffset)
        {
            for (int i = 0; i < AccNb; i++)
            {
                ulong key = ReadU64(secret, secretOffset + 8 * i);
                ulong a = acc[i];
                a = XorShift64(a, 47);
                a ^= key;
                a = unchecked(a * Prime32_1);
                acc[i] = a;
            }
        }

        private static ulong MergeAccs(ulong[] acc, byte[] secret, int secretOffset, ulong start)
        {
            ulong result = start;
            for (int i = 0; i < 4; i++)
            {
                result += Mix2Accs(acc, 2 * i, secret, secretOffset + 16 * i);
            }
            return Avalanche(result);
        }

        private static ulong Mix2Accs(ulong[] acc, int accOffset, byte[] secret, int secretOffset)
        {
            return Mul128Fold64(
                acc[accOffset] ^ ReadU64(secret, secretOffset),
                acc[accOffset + 1] ^ ReadU64(secret, secretOffset + 8)
            );
        }

        private static uint ByteSwap32(uint value)
        {
            return ((value & 0x000000FFU) << 24)
                | ((value & 0x0000FF00U) << 8)
                | ((value & 0x00FF0000U) >> 8)
                | ((value & 0xFF000000U) >> 24);
        }

        private static ulong ByteSwap64(ulong value)
        {
            return ((value & 0x00000000000000FFUL) << 56)
                | ((value & 0x000000000000FF00UL) << 40)
                | ((value & 0x0000000000FF0000UL) << 24)
                | ((value & 0x00000000FF000000UL) << 8)
                | ((value & 0x000000FF00000000UL) >> 8)
                | ((value & 0x0000FF0000000000UL) >> 24)
                | ((value & 0x00FF000000000000UL) >> 40)
                | ((value & 0xFF00000000000000UL) >> 56);
        }

        // Convenience: hash UTF-8 of a string.
        public static ulong HashUtf8(string s)
        {
            byte[] bytes = System.Text.Encoding.UTF8.GetBytes(s);
            return Hash(bytes);
        }
    }
}
