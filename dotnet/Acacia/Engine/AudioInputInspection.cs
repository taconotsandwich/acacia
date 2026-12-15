namespace Acacia.Engine;

public sealed record AudioInputInspection(
    AudioInputPermission Permission,
    string? Error,
    IReadOnlyList<AudioInputSessionInspection> Sessions
);
