namespace Acacia.Engine;

public static partial class AudioDevices
{
    public static IDisposable OnListChanged(Action callback) => AudioEventDispatcher.OnDeviceListChanged(callback);
}
