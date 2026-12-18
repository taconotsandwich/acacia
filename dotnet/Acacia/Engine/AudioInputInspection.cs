using Acacia.Engine.Audio;

namespace Acacia.Engine;

internal sealed record AudioInputInspection(
    AudioInputPermission Permission,
    string? Error,
    IReadOnlyList<AudioInputSessionInspection> Sessions
);
