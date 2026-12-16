namespace Acacia.Engine;

internal static unsafe class ClockNameCodec
{
    internal const int MaxUtf8Bytes = 64;

    internal static string ReadClockName(Func<IntPtr, int, IntPtr, StatusCode> reader, Action<StatusCode> check)
    {
        byte* buffer = stackalloc byte[MaxUtf8Bytes];
        uint written = 0;
        check(reader((IntPtr)buffer, MaxUtf8Bytes, (IntPtr)(&written)));
        if (written > MaxUtf8Bytes)
            throw new InvalidOperationException($"Native clock name length {written} exceeds {MaxUtf8Bytes} bytes.");
        return written == 0 ? string.Empty : System.Text.Encoding.UTF8.GetString(buffer, (int)written);
    }

    internal static void WriteClockName(
        string name,
        bool allowEmpty,
        Func<IntPtr, int, StatusCode> writer,
        Action<StatusCode> check
    )
    {
        ArgumentNullException.ThrowIfNull(name);
        if (allowEmpty && name.Length == 0)
        {
            check(writer(IntPtr.Zero, 0));
            return;
        }
        if (string.IsNullOrWhiteSpace(name) || name.Trim() != name)
            throw new ArgumentException("Clock name must not be empty or have surrounding whitespace.", nameof(name));
        int byteCount = System.Text.Encoding.UTF8.GetByteCount(name);
        if (byteCount > MaxUtf8Bytes)
            throw new ArgumentException($"Clock name exceeds {MaxUtf8Bytes} UTF-8 bytes.", nameof(name));
        byte* buffer = stackalloc byte[MaxUtf8Bytes];
        int encoded = System.Text.Encoding.UTF8.GetBytes(name.AsSpan(), new Span<byte>(buffer, MaxUtf8Bytes));
        check(writer((IntPtr)buffer, encoded));
    }
}
