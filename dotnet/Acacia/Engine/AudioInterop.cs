namespace Acacia.Engine;

internal static unsafe class AudioInterop
{
    internal delegate int TextReader(uint id, IntPtr buffer, int capacity);

    internal static bool ReadBool(byte value, string operation) => value switch
    {
        0 => false,
        1 => true,
        _ => throw new InvalidOperationException(NativeErrors.Describe(operation)),
    };

    internal static void Check(StatusCode status, string operation)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe(operation, status));
    }

    internal static string ReadText(uint id, TextReader reader)
    {
        int length = reader(id, IntPtr.Zero, 0);
        if (length < 0)
            throw new InvalidOperationException(NativeErrors.Describe("Audio name read failed"));
        byte[] bytes = new byte[length];
        fixed (byte* buffer = bytes)
        {
            if (reader(id, (IntPtr)buffer, bytes.Length) != bytes.Length)
                throw new InvalidOperationException("Audio name changed while being read.");
        }
        return RuntimeReferenceGuards.GetUtf8String(bytes);
    }
}
