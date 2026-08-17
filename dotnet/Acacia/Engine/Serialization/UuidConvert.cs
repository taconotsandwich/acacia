namespace Acacia.Engine.Serialization;

/// <summary>
/// Converts between .NET Guid layout (mixed-endian) and RFC 4122 big-endian
/// byte order used by Rust's uuid crate across the FFI boundary.
/// </summary>
internal static class UuidConvert
{
    /// <summary>
    /// Read 16 big-endian bytes (RFC 4122) and return a .NET Guid.
    /// .NET Guid stores the first three groups in little-endian on LE platforms,
    /// while RFC 4122 stores them in big-endian.
    /// </summary>
    internal static unsafe Guid FromBigEndian(byte* src)
    {
        byte[] buf = new byte[16];
        for (int i = 0; i < 16; i++) buf[i] = src[i];

        // Swap bytes in Data1 (4 bytes), Data2 (2 bytes), Data3 (2 bytes)
        if (BitConverter.IsLittleEndian)
        {
            (buf[0], buf[3]) = (buf[3], buf[0]);
            (buf[1], buf[2]) = (buf[2], buf[1]);
            (buf[4], buf[5]) = (buf[5], buf[4]);
            (buf[6], buf[7]) = (buf[7], buf[6]);
        }

        return new Guid(buf);
    }

    /// <summary>
    /// Write a .NET Guid as 16 big-endian bytes (RFC 4122) to the destination.
    /// </summary>
    internal static unsafe void ToBigEndian(Guid guid, byte* dst)
    {
        byte[] buf = guid.ToByteArray();

        // Swap back to big-endian for Data1, Data2, Data3
        if (BitConverter.IsLittleEndian)
        {
            (buf[0], buf[3]) = (buf[3], buf[0]);
            (buf[1], buf[2]) = (buf[2], buf[1]);
            (buf[4], buf[5]) = (buf[5], buf[4]);
            (buf[6], buf[7]) = (buf[7], buf[6]);
        }

        for (int i = 0; i < 16; i++) dst[i] = buf[i];
    }
}
