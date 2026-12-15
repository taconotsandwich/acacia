#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_NETWORKING
using System.Security.Cryptography;

namespace Acacia.Engine.Networking;

internal static class Base64Url
{
    public static string Encode(ReadOnlySpan<byte> bytes) =>
        Convert.ToBase64String(bytes).TrimEnd('=').Replace('+', '-').Replace('/', '_');

    public static byte[] Decode(string text, int maxBytes)
    {
        if (text.Length == 0 || text.Length > checked(((maxBytes + 2) / 3) * 4))
            throw new FormatException("Base64url value is empty or exceeds the configured limit.");
        foreach (char value in text)
        {
            if (
                !(
                    value is >= 'A' and <= 'Z'
                    || value is >= 'a' and <= 'z'
                    || value is >= '0' and <= '9'
                    || value is '-' or '_'
                )
            )
            {
                throw new FormatException("Base64url value is not canonical.");
            }
        }
        int remainder = text.Length % 4;
        if (remainder == 1)
            throw new FormatException("Base64url value has an invalid length.");
        string padded = text.Replace('-', '+').Replace('_', '/');
        if (remainder != 0)
            padded = padded.PadRight(padded.Length + (4 - remainder), '=');
        byte[] decoded = Convert.FromBase64String(padded);
        if (decoded.Length > maxBytes || !string.Equals(Encode(decoded), text, StringComparison.Ordinal))
        {
            CryptographicOperations.ZeroMemory(decoded);
            throw new FormatException("Base64url value exceeds the configured limit or is not canonical.");
        }
        return decoded;
    }
}
#endif
