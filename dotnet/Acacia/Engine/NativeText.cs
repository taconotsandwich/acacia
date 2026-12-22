namespace Acacia.Engine;

internal static class NativeText
{
    /// <summary>
    /// Read the text an export copies out, or null when it has none.
    /// <paramref name="read"/> takes the buffer and its size and returns the text's UTF-8 byte length, writing the
    /// text only when the buffer holds all of it. It returns -1 when there is no text and any other negative number
    /// when the call failed, which throws <paramref name="failure"/> with the native detail.
    /// </summary>
    internal static unsafe string? ReadOptional(Func<IntPtr, int, int> read, string failure)
    {
        int length = read(IntPtr.Zero, 0);
        if (length == -1)
            return null;
        if (length < 0)
            throw new InvalidOperationException(NativeErrors.Describe(failure));
        if (length == 0)
            return string.Empty;

        byte[] bytes = new byte[length];
        fixed (byte* ptr = bytes)
        {
            int required = read((IntPtr)ptr, bytes.Length);
            if (required == -1)
                return null;
            if (required < 0)
                throw new InvalidOperationException(NativeErrors.Describe(failure));
            if (required != bytes.Length)
                throw new InvalidOperationException(
                    NativeErrors.Describe($"{failure}: the text's length changed between two reads")
                );
        }

        return RuntimeReferenceGuards.GetUtf8String(bytes);
    }
}
