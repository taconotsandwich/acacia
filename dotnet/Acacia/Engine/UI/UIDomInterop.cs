using System.Text;

namespace Acacia.Engine.UI;

internal static class UIDomInterop
{
    private static readonly UTF8Encoding StrictUtf8 = new(
        encoderShouldEmitUTF8Identifier: false,
        throwOnInvalidBytes: true
    );

    internal static void ThrowIfFailed(StatusCode status, Entity entity, string operation)
    {
        if (status == StatusCode.Ok)
            return;
        if (UICommandException.TakeLast(NativeErrors.Describe(operation, status)) is { } refused)
            throw refused;
        switch (status)
        {
            case StatusCode.EntityDead:
                throw new InvalidEntityException((uint)(entity.Bits & 0xFFFFFFFF));
            case StatusCode.InvalidArgument:
                throw new ArgumentException(NativeErrors.Describe(operation, status));
            default:
                throw new InvalidOperationException(NativeErrors.Describe(operation, status));
        }
    }

    internal static byte[] EncodeUtf8(string value, string paramName)
    {
        ArgumentNullException.ThrowIfNull(value, paramName);
        return value.Length == 0 ? Array.Empty<byte>() : StrictUtf8.GetBytes(value);
    }

    internal static unsafe string ReadString(
        Entity entity,
        string operation,
        Func<IntPtr, int, IntPtr, StatusCode> probe
    )
    {
        Span<byte> stack = stackalloc byte[256];
        uint needed = 0;
        fixed (byte* ptr = stack)
        {
            StatusCode status = probe((IntPtr)ptr, stack.Length, (IntPtr)(&needed));
            ThrowIfFailed(status, entity, operation);
        }
        if (needed == 0)
            return string.Empty;
        if (needed <= (uint)stack.Length)
            return StrictUtf8.GetString(stack[..(int)needed]);
        byte[] buffer = new byte[checked((int)needed)];
        uint written = 0;
        fixed (byte* ptr = buffer)
        {
            StatusCode status = probe((IntPtr)ptr, buffer.Length, (IntPtr)(&written));
            ThrowIfFailed(status, entity, operation);
        }
        return StrictUtf8.GetString(buffer, 0, checked((int)Math.Min(written, (uint)buffer.Length)));
    }

    internal static unsafe string? TryReadStringAllowUnsupported(
        Entity entity,
        string operation,
        Func<IntPtr, int, IntPtr, StatusCode> probe
    )
    {
        Span<byte> stack = stackalloc byte[256];
        uint needed = 0;
        fixed (byte* ptr = stack)
        {
            StatusCode status = probe((IntPtr)ptr, stack.Length, (IntPtr)(&needed));
            if (status == StatusCode.Unsupported)
                return null;
            ThrowIfFailed(status, entity, operation);
        }
        if (needed == 0)
            return string.Empty;
        if (needed <= (uint)stack.Length)
            return StrictUtf8.GetString(stack[..(int)needed]);
        byte[] buffer = new byte[checked((int)needed)];
        uint written = 0;
        fixed (byte* ptr = buffer)
        {
            StatusCode status = probe((IntPtr)ptr, buffer.Length, (IntPtr)(&written));
            if (status == StatusCode.Unsupported)
                return null;
            ThrowIfFailed(status, entity, operation);
        }
        return StrictUtf8.GetString(buffer, 0, checked((int)Math.Min(written, (uint)buffer.Length)));
    }

    internal static unsafe byte[] ReadBytes(
        Entity entity,
        string operation,
        Func<IntPtr, int, IntPtr, StatusCode> probe
    )
    {
        Span<byte> stack = stackalloc byte[256];
        uint needed = 0;
        fixed (byte* ptr = stack)
        {
            StatusCode status = probe((IntPtr)ptr, stack.Length, (IntPtr)(&needed));
            ThrowIfFailed(status, entity, operation);
        }
        if (needed == 0)
            return Array.Empty<byte>();
        if (needed <= (uint)stack.Length)
            return stack[..(int)needed].ToArray();
        byte[] buffer = new byte[checked((int)needed)];
        uint written = 0;
        fixed (byte* ptr = buffer)
        {
            StatusCode status = probe((IntPtr)ptr, buffer.Length, (IntPtr)(&written));
            ThrowIfFailed(status, entity, operation);
        }
        int count = checked((int)Math.Min(written, (uint)buffer.Length));
        return count == buffer.Length ? buffer : buffer[..count];
    }

    internal static unsafe byte[]? ReadOptionalBytes(
        Entity entity,
        string operation,
        Func<IntPtr, IntPtr, int, IntPtr, StatusCode> probe
    )
    {
        Span<byte> stack = stackalloc byte[256];
        byte present = 0;
        uint needed = 0;
        fixed (byte* ptr = stack)
        {
            StatusCode status = probe((IntPtr)(&present), (IntPtr)ptr, stack.Length, (IntPtr)(&needed));
            ThrowIfFailed(status, entity, operation);
        }
        if (present == 0)
            return null;
        if (needed == 0)
            return Array.Empty<byte>();
        if (needed <= (uint)stack.Length)
            return stack[..(int)needed].ToArray();
        byte[] buffer = new byte[checked((int)needed)];
        uint written = 0;
        fixed (byte* ptr = buffer)
        {
            StatusCode status = probe((IntPtr)(&present), (IntPtr)ptr, buffer.Length, (IntPtr)(&written));
            ThrowIfFailed(status, entity, operation);
        }
        if (present == 0)
            return null;
        int count = checked((int)Math.Min(written, (uint)buffer.Length));
        return count == buffer.Length ? buffer : buffer[..count];
    }

    internal static unsafe string? ReadOptionalString(
        Entity entity,
        string operation,
        Func<IntPtr, IntPtr, int, IntPtr, StatusCode> probe
    )
    {
        byte[]? bytes = ReadOptionalBytes(entity, operation, probe);
        return bytes is null ? null : StrictUtf8.GetString(bytes);
    }

    internal static unsafe Element[] ReadElements(
        Entity canvas,
        Entity entity,
        string operation,
        Func<IntPtr, int, IntPtr, StatusCode> probe
    )
    {
        Span<Entity> stack = stackalloc Entity[32];
        uint needed = 0;
        fixed (Entity* ptr = stack)
        {
            StatusCode status = probe((IntPtr)ptr, stack.Length, (IntPtr)(&needed));
            ThrowIfFailed(status, entity, operation);
        }
        if (needed == 0)
            return Array.Empty<Element>();
        if (needed <= (uint)stack.Length)
        {
            var result = new Element[(int)needed];
            for (int i = 0; i < result.Length; i++)
                result[i] = new Element(canvas, stack[i]);
            return result;
        }
        var raw = new Entity[checked((int)needed)];
        uint written = 0;
        fixed (Entity* ptr = raw)
        {
            StatusCode status = probe((IntPtr)ptr, raw.Length, (IntPtr)(&written));
            ThrowIfFailed(status, entity, operation);
        }
        int count = checked((int)Math.Min(written, (uint)raw.Length));
        var elements = new Element[count];
        for (int i = 0; i < count; i++)
            elements[i] = new Element(canvas, raw[i]);
        return elements;
    }
}
