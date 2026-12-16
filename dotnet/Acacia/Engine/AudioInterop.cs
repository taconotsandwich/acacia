namespace Acacia.Engine;

internal static unsafe class AudioInterop
{
    internal delegate int TextReader(uint id, IntPtr buffer, int capacity);

    internal static bool ReadBool(byte value, string operation) =>
        value switch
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

    internal static string ReadEntityString(
        Entity entity,
        Func<Entity, IntPtr, int, IntPtr, StatusCode> reader,
        string operation
    )
    {
        int length;
        Check(reader(entity, IntPtr.Zero, 0, (IntPtr)(&length)), operation);
        if (length == 0)
            return string.Empty;
        byte[] bytes = new byte[length];
        fixed (byte* buffer = bytes)
            Check(reader(entity, (IntPtr)buffer, bytes.Length, (IntPtr)(&length)), operation);
        return RuntimeReferenceGuards.GetUtf8String(bytes);
    }

    internal static void WriteEntityString(
        Entity entity,
        string value,
        Func<Entity, IntPtr, int, StatusCode> writer,
        string operation
    )
    {
        ArgumentNullException.ThrowIfNull(value);
        byte[] bytes = System.Text.Encoding.UTF8.GetBytes(value);
        fixed (byte* buffer = bytes)
            Check(writer(entity, (IntPtr)buffer, bytes.Length), operation);
    }

    internal static string? ReadOptionalEntityString(
        Entity entity,
        Func<Entity, IntPtr, IntPtr, int, IntPtr, StatusCode> reader,
        string operation
    )
    {
        byte has;
        int length;
        Check(reader(entity, (IntPtr)(&has), IntPtr.Zero, 0, (IntPtr)(&length)), operation);
        if (has == 0)
            return null;
        if (length == 0)
            return string.Empty;
        byte[] bytes = new byte[length];
        fixed (byte* buffer = bytes)
            Check(reader(entity, (IntPtr)(&has), (IntPtr)buffer, bytes.Length, (IntPtr)(&length)), operation);
        return RuntimeReferenceGuards.GetUtf8String(bytes);
    }

    internal static void WriteOptionalEntityString(
        Entity entity,
        string? value,
        Func<Entity, byte, IntPtr, int, StatusCode> writer,
        string operation
    )
    {
        if (value is null)
        {
            Check(writer(entity, 0, IntPtr.Zero, 0), operation);
            return;
        }
        byte[] bytes = System.Text.Encoding.UTF8.GetBytes(value);
        fixed (byte* buffer = bytes)
            Check(writer(entity, 1, (IntPtr)buffer, bytes.Length), operation);
    }

    internal static float ReadEntityFloat(Entity entity, Func<Entity, IntPtr, StatusCode> reader, string operation)
    {
        float value;
        Check(reader(entity, (IntPtr)(&value)), operation);
        return value;
    }

    internal static void WriteEntityFloat(
        Entity entity,
        float value,
        Func<Entity, float, StatusCode> writer,
        string operation
    ) => Check(writer(entity, value), operation);
}
