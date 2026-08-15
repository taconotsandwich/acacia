using System;
using System.Security.Cryptography;
using Acacia.Engine.Serialization;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// Guards the self-contained <see cref="ManagedSha256"/> used for asset-id
/// derivation. The implementation exists so hashing carries no dependency on
/// platform OpenSSL (absent on Android bionic targets). These tests prove it is
/// byte-identical to the standard algorithm, so derived asset ids never change.
/// </summary>
public class ManagedSha256Tests
{
    private static string Hex(ReadOnlySpan<byte> bytes)
    {
        Span<char> chars = stackalloc char[bytes.Length * 2];
        const string digits = "0123456789abcdef";
        for (int i = 0; i < bytes.Length; i++)
        {
            chars[i * 2] = digits[bytes[i] >> 4];
            chars[i * 2 + 1] = digits[bytes[i] & 0xF];
        }
        return new string(chars);
    }

    private static byte[] Hash(byte[] input)
    {
        var output = new byte[32];
        ManagedSha256.HashData(input, output);
        return output;
    }

    [Theory]
    // NIST FIPS 180-4 / RFC 6234 known-answer vectors.
    [InlineData("", "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855")]
    [InlineData("abc", "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad")]
    [InlineData(
        "abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq",
        "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1")]
    public void MatchesKnownVectors(string input, string expectedHex)
    {
        var hash = Hash(System.Text.Encoding.ASCII.GetBytes(input));
        Assert.Equal(expectedHex, Hex(hash));
    }

    [Fact]
    public void MatchesKnownVector_OneMillionA()
    {
        // FIPS 180-4 example: 1,000,000 repetitions of 'a'. Exercises many blocks.
        var input = new byte[1_000_000];
        Array.Fill(input, (byte)'a');
        var hash = Hash(input);
        Assert.Equal(
            "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0",
            Hex(hash));
    }

    [Fact]
    public void MatchesFrameworkAcrossAllPaddingBoundaries()
    {
        // Lengths 0..200 cross every padding edge: the in-block path, the
        // overflow path where 0x80 leaves no room for the length (remaining
        // 56..63), exact block multiples, and multi-block messages.
        var rng = new Random(0x5EED);
        for (int len = 0; len <= 200; len++)
        {
            var input = new byte[len];
            rng.NextBytes(input);

            var expected = SHA256.HashData(input);
            var actual = Hash(input);

            Assert.True(
                expected.AsSpan().SequenceEqual(actual),
                $"SHA-256 mismatch at length {len}: expected {Hex(expected)}, got {Hex(actual)}");
        }
    }

    [Fact]
    public unsafe void AssetIdFromStableName_IsDeterministicAndMatchesFrameworkDerivation()
    {
        // The derived id must equal what the previous OpenSSL-backed SHA-256 path
        // produced, so existing serialized asset references keep resolving. Run
        // FromStableName's exact post-processing on the framework hash and confirm
        // the real FromStableName (now on the managed hash) lands on the same Guid.
        string[] names =
        [
            "Materials/Default",
            "worlds/main.acacia",
            "a",
            "ünîcødé/asset name with spaces",
        ];

        Span<byte> uuid = stackalloc byte[16];
        foreach (var name in names)
        {
            var id = AssetId.FromStableName(name);

            var frameworkHash = SHA256.HashData(System.Text.Encoding.UTF8.GetBytes(name));
            frameworkHash.AsSpan(0, 16).CopyTo(uuid);
            uuid[6] = (byte)((uuid[6] & 0x0F) | 0x50);
            uuid[8] = (byte)((uuid[8] & 0x3F) | 0x80);
            Guid expected;
            fixed (byte* ptr = uuid)
            {
                expected = UuidConvert.FromBigEndian(ptr);
            }

            Assert.Equal(expected, id.Value);
            Assert.Equal(id, AssetId.FromStableName(name));
        }
    }
}
