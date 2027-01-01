namespace Acacia.Engine;

internal enum ScriptDispatchControlKind : ushort
{
    BeginFrame = 0,
    EndFrame = 1,
    Awake = 2,
    Enable = 3,
    Disable = 4,
    Destroy = 5,
    RetireReferences = 6,
    PumpEvents = 7,
    EntityDestroyed = 12,
    BindAttachment = 13,
    ApplicationQuit = 14,
    ApplicationFocusGained = 15,
    ApplicationFocusLost = 16,
    InvokeMethod = 17,
    InputFixedStep = 18,
    InputProviders = 19,
    DispatchUIEvent = 20,
    ReleaseGCHandles = 21,
    ApplicationSuspended = 22,
    ApplicationResumed = 23,
    LowMemory = 24,
    FixedUpdateWaits = 25,
    EndOfFrameWaits = 26,
}
