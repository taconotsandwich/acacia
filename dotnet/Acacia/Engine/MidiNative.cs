using Acacia.Engine.Audio;

namespace Acacia.Engine;

internal static unsafe class MidiNative
{
    internal static string ReadText(Func<IntPtr, int, int> read)
    {
        int length = read(IntPtr.Zero, 0);
        if (length < 0)
            throw AudioException.Failure("MIDI metadata read failed");
        byte[] bytes = new byte[length];
        fixed (byte* data = bytes)
            if (read((IntPtr)data, length) != length)
                throw AudioException.Failure("MIDI metadata changed while being read");
        return RuntimeReferenceGuards.GetUtf8String(bytes);
    }

    internal static int Count(int value, string operation)
    {
        if (value < 0)
            throw AudioException.Failure(operation);
        return value;
    }
}
