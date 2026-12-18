namespace Acacia.Engine.Audio;

/// <summary>A retained session transition, including its cause and activation result.</summary>
public readonly record struct AudioSessionChange(
    AudioSessionState State,
    AudioSessionReason Reason,
    AudioSessionRecovery Recovery
);
