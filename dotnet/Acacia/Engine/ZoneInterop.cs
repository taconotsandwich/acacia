namespace Acacia.Engine;

internal static unsafe class ZoneInterop
{
    internal delegate StatusCode ZoneNativeCall(Entity entity, nint data);

    internal static T ReadData<T>(Entity entity, ZoneNativeCall getter, string failureMessage)
        where T : unmanaged
    {
        T data;
        Check(getter(entity, (nint)(&data)), failureMessage);
        return data;
    }

    internal static void WriteData<T>(Entity entity, T data, ZoneNativeCall setter, string failureMessage)
        where T : unmanaged =>
        Check(setter(entity, (nint)(&data)), failureMessage);

    internal static void Check(StatusCode status, string failureMessage)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe(failureMessage, status));
    }
}
