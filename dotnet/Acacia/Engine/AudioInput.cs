namespace Acacia.Engine;

public static partial class AudioInput
{
    public static IDisposable OnDeviceLost(Action callback) => AudioEventDispatcher.OnInputDeviceLost(callback);
    public static IDisposable OnPermissionChanged(Action<AudioInputPermission> callback) => AudioEventDispatcher.OnInputPermissionChanged(callback);
}
