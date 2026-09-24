namespace Acacia.Engine;

public static partial class Audio
{
    public static IDisposable OnOutputDeviceChanged(Action callback) => AudioEventDispatcher.OnOutputDeviceChanged(callback);
    public static IDisposable OnOutputDeviceFailed(Action callback) => AudioEventDispatcher.OnOutputDeviceFailed(callback);
}
