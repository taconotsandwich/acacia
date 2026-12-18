namespace Acacia.Engine.Audio;

public enum AudioSessionReason : byte
{
    Unknown = 0,
    Interruption = 1,
    AppSuspended = 2,
    MicrophoneMuted = 3,
    RouteUnavailable = 4,
    MediaServicesLost = 5,
    MediaServicesReset = 6,
    AudioFocus = 7,
    BrowserSuspended = 8,
    BrowserFailure = 9,
    DeviceFailure = 10,
    RouteChanged = 11,
}
