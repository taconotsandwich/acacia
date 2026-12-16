namespace Acacia.Engine;

/// <summary>
/// Self-contained, allocation-free SHA-256 (FIPS 180-4).
///
/// Used for deterministic asset-id derivation so hashing carries no dependency
/// on a platform crypto library. .NET's <c>System.Security.Cryptography.SHA256</c>
/// binds to OpenSSL on Unix-family targets; Android (and other bionic RIDs) ship
/// no inbox libssl, so the first hash aborts the process with
/// "No usable version of libssl was found". This implementation is byte-identical
/// to the standard algorithm, so derived ids are unchanged across every platform.
/// </summary>
internal static class ManagedSha256
{
    // FIPS 180-4 section 4.2.2: the first 32 bits of the fractional parts of the
    // cube roots of the first 64 primes.
    private static ReadOnlySpan<uint> K =>
        [
            0x428a2f98,
            0x71374491,
            0xb5c0fbcf,
            0xe9b5dba5,
            0x3956c25b,
            0x59f111f1,
            0x923f82a4,
            0xab1c5ed5,
            0xd807aa98,
            0x12835b01,
            0x243185be,
            0x550c7dc3,
            0x72be5d74,
            0x80deb1fe,
            0x9bdc06a7,
            0xc19bf174,
            0xe49b69c1,
            0xefbe4786,
            0x0fc19dc6,
            0x240ca1cc,
            0x2de92c6f,
            0x4a7484aa,
            0x5cb0a9dc,
            0x76f988da,
            0x983e5152,
            0xa831c66d,
            0xb00327c8,
            0xbf597fc7,
            0xc6e00bf3,
            0xd5a79147,
            0x06ca6351,
            0x14292967,
            0x27b70a85,
            0x2e1b2138,
            0x4d2c6dfc,
            0x53380d13,
            0x650a7354,
            0x766a0abb,
            0x81c2c92e,
            0x92722c85,
            0xa2bfe8a1,
            0xa81a664b,
            0xc24b8b70,
            0xc76c51a3,
            0xd192e819,
            0xd6990624,
            0xf40e3585,
            0x106aa070,
            0x19a4c116,
            0x1e376c08,
            0x2748774c,
            0x34b0bcb5,
            0x391c0cb3,
            0x4ed8aa4a,
            0x5b9cca4f,
            0x682e6ff3,
            0x748f82ee,
            0x78a5636f,
            0x84c87814,
            0x8cc70208,
            0x90befffa,
            0xa4506ceb,
            0xbef9a3f7,
            0xc67178f2,
        ];

    /// <summary>
    /// Computes the SHA-256 digest of <paramref name="source"/> and writes the
    /// 32-byte result into <paramref name="destination"/>.
    /// </summary>
    public static void HashData(ReadOnlySpan<byte> source, Span<byte> destination)
    {
        if (destination.Length < 32)
            throw new ArgumentException("Destination must be at least 32 bytes.", nameof(destination));

        // Initial hash values (FIPS 180-4 section 5.3.3): the first 32 bits of the
        // fractional parts of the square roots of the first 8 primes.
        uint h0 = 0x6a09e667,
            h1 = 0xbb67ae85,
            h2 = 0x3c6ef372,
            h3 = 0xa54ff53a;
        uint h4 = 0x510e527f,
            h5 = 0x9b05688c,
            h6 = 0x1f83d9ab,
            h7 = 0x5be0cd19;

        ulong bitLength = (ulong)source.Length * 8;

        Span<uint> w = stackalloc uint[64];
        Span<byte> block = stackalloc byte[64];

        // Hash every whole 64-byte block straight from the source.
        int offset = 0;
        while (source.Length - offset >= 64)
        {
            ProcessBlock(source.Slice(offset, 64), w, ref h0, ref h1, ref h2, ref h3, ref h4, ref h5, ref h6, ref h7);
            offset += 64;
        }

        // Padding (FIPS 180-4 section 5.1.1): copy the tail, append a 0x80 byte,
        // then zeros, then the 64-bit big-endian message length. The padded tail
        // is one block, or two when the 0x80 marker leaves no room for the length.
        int remaining = source.Length - offset;
        block.Clear();
        source.Slice(offset, remaining).CopyTo(block);
        block[remaining] = 0x80;

        if (remaining >= 56)
        {
            ProcessBlock(block, w, ref h0, ref h1, ref h2, ref h3, ref h4, ref h5, ref h6, ref h7);
            block.Clear();
        }

        for (int i = 0; i < 8; i++)
            block[63 - i] = (byte)(bitLength >> (8 * i));
        ProcessBlock(block, w, ref h0, ref h1, ref h2, ref h3, ref h4, ref h5, ref h6, ref h7);

        WriteBigEndian(destination, 0, h0);
        WriteBigEndian(destination, 4, h1);
        WriteBigEndian(destination, 8, h2);
        WriteBigEndian(destination, 12, h3);
        WriteBigEndian(destination, 16, h4);
        WriteBigEndian(destination, 20, h5);
        WriteBigEndian(destination, 24, h6);
        WriteBigEndian(destination, 28, h7);
    }

    private static void ProcessBlock(
        ReadOnlySpan<byte> block,
        Span<uint> w,
        ref uint h0,
        ref uint h1,
        ref uint h2,
        ref uint h3,
        ref uint h4,
        ref uint h5,
        ref uint h6,
        ref uint h7
    )
    {
        for (int i = 0; i < 16; i++)
        {
            int j = i * 4;
            w[i] = ((uint)block[j] << 24) | ((uint)block[j + 1] << 16) | ((uint)block[j + 2] << 8) | block[j + 3];
        }
        for (int i = 16; i < 64; i++)
        {
            uint s0 = RotateRight(w[i - 15], 7) ^ RotateRight(w[i - 15], 18) ^ (w[i - 15] >> 3);
            uint s1 = RotateRight(w[i - 2], 17) ^ RotateRight(w[i - 2], 19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16] + s0 + w[i - 7] + s1;
        }

        uint a = h0,
            b = h1,
            c = h2,
            d = h3,
            e = h4,
            f = h5,
            g = h6,
            h = h7;
        for (int i = 0; i < 64; i++)
        {
            uint sig1 = RotateRight(e, 6) ^ RotateRight(e, 11) ^ RotateRight(e, 25);
            uint ch = (e & f) ^ (~e & g);
            uint t1 = h + sig1 + ch + K[i] + w[i];
            uint sig0 = RotateRight(a, 2) ^ RotateRight(a, 13) ^ RotateRight(a, 22);
            uint maj = (a & b) ^ (a & c) ^ (b & c);
            uint t2 = sig0 + maj;
            h = g;
            g = f;
            f = e;
            e = d + t1;
            d = c;
            c = b;
            b = a;
            a = t1 + t2;
        }

        h0 += a;
        h1 += b;
        h2 += c;
        h3 += d;
        h4 += e;
        h5 += f;
        h6 += g;
        h7 += h;
    }

    private static uint RotateRight(uint value, int bits) => (value >> bits) | (value << (32 - bits));

    private static void WriteBigEndian(Span<byte> destination, int offset, uint value)
    {
        destination[offset] = (byte)(value >> 24);
        destination[offset + 1] = (byte)(value >> 16);
        destination[offset + 2] = (byte)(value >> 8);
        destination[offset + 3] = (byte)value;
    }
}
