#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_NETWORKING

namespace Acacia.Engine.Networking;

public sealed class JoinTicketValidationOptions
{
    public required string Audience { get; init; }
    public TimeSpan ClockSkewSeconds { get; init; } = TimeSpan.FromSeconds(5);
    public TimeSpan MaxLifetimeSeconds { get; init; } = TimeSpan.FromMinutes(5);
    public int ReplayCapacity { get; init; } = 4096;
}
#endif
