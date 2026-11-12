namespace Acacia.Engine.Serialization;

/// <summary>
/// Converts between .NET Guid values and the RFC 4122 big-endian byte order used by
/// Rust's uuid crate across the FFI boundary.
/// </summary>
internal static class UuidConvert
{
    /// <summary>
    /// Read the first 16 bytes of <paramref name="source"/> as an RFC 4122 big-endian UUID.
    /// </summary>
    internal static Guid FromBigEndian(ReadOnlySpan<byte> source) => new(source[..16], bigEndian: true);

    /// <summary>
    /// Write a .NET Guid as 16 big-endian bytes (RFC 4122) to the start of the destination.
    /// </summary>
    internal static void ToBigEndian(Guid guid, Span<byte> destination) =>
        guid.TryWriteBytes(destination[..16], bigEndian: true, out _);

    /// <summary>
    /// Parse a UUID string, rejecting blank, malformed and all-zero values.
    /// </summary>
    internal static bool TryParseNonEmpty(string? value, out Guid guid)
    {
        guid = Guid.Empty;
        return !string.IsNullOrWhiteSpace(value) && Guid.TryParse(value, out guid) && guid != Guid.Empty;
    }
}
