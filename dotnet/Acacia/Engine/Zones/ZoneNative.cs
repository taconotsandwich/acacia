namespace Acacia.Engine.Zones;

internal static class ZoneNative
{
    internal delegate StatusCode BufferCall(IntPtr buffer, uint capacity, IntPtr required);

    internal static void Check(StatusCode status)
    {
        if (status == StatusCode.Ok)
            return;
        string message = NativeErrors.Describe("Zone operation failed", status);
        ZoneErrorCode code =
            status == StatusCode.InvalidHandle ? ZoneErrorCode.StaleHandle : ZoneErrorCode.InvalidValue;
        foreach (ZoneErrorCode candidate in Enum.GetValues<ZoneErrorCode>())
            if (message.Contains(candidate + ":", StringComparison.Ordinal))
            {
                code = candidate;
                break;
            }
        string? Context(string key)
        {
            string marker = "(" + key + " '";
            int start = message.IndexOf(marker, StringComparison.Ordinal);
            if (start < 0)
                return null;
            start += marker.Length;
            int end = message.IndexOf("')", start, StringComparison.Ordinal);
            return end < 0 ? null : message[start..end];
        }
        throw new ZoneException(code, message, typeName: Context("type"), field: Context("field"));
    }

    internal static unsafe byte[] Read(BufferCall call)
    {
        uint required = 0;
        var status = call(IntPtr.Zero, 0, (IntPtr)(&required));
        if (status != StatusCode.Ok && !(status == StatusCode.InvalidArgument && required > 0))
            Check(status);
        if (required == 0)
            return Array.Empty<byte>();
        byte[] bytes = new byte[checked((int)required)];
        fixed (byte* ptr = bytes)
            Check(call((IntPtr)ptr, required, (IntPtr)(&required)));
        if (required != bytes.Length)
            throw new ZoneException(ZoneErrorCode.InvalidValue, "Native zone output length changed.");
        return bytes;
    }
}
