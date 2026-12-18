using Acacia.Engine.Audio;

namespace Acacia.Engine;

internal sealed record AudioInputSessionInspection(
    ulong Id,
    bool Capturing,
    bool Suspended,
    AudioInputFormat? Format,
    ulong AvailableFrames,
    AudioInputPosition Position,
    AudioInputDiagnostics Diagnostics,
    AudioInputProcessingStatus? Processing,
    AudioVoiceId? MonitorVoice,
    AudioInputDriftStatus? MonitorDrift,
    string? Error
);
