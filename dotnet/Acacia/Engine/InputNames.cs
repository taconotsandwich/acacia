namespace Acacia.Engine;

internal static class InputNames
{
    internal static uint Parse(byte kind, string? text) =>
        string.IsNullOrEmpty(text) ? 0 : Parse(kind, RuntimeReferenceGuards.StrictUtf8.GetBytes(text));

    internal static unsafe uint Parse(byte kind, ReadOnlySpan<byte> bytes)
    {
        fixed (byte* ptr = bytes)
            return NativeMethods.acacia_input_intern_name(kind, (IntPtr)ptr, bytes.Length);
    }

    internal static unsafe string Read(uint id, byte part = 0)
    {
        if (id == 0)
            return string.Empty;
        int length = NativeMethods.acacia_input_interned_name(id, part, IntPtr.Zero, 0);
        if (length <= 0)
            return string.Empty;
        byte[] bytes = new byte[length];
        fixed (byte* ptr = bytes)
        {
            if (NativeMethods.acacia_input_interned_name(id, part, (IntPtr)ptr, length) != length)
                throw new InvalidOperationException("Input name changed while reading.");
        }
        return RuntimeReferenceGuards.StrictUtf8.GetString(bytes);
    }
}
