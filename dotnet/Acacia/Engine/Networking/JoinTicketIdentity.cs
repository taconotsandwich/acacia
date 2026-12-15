#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_NETWORKING

namespace Acacia.Engine.Networking;

public sealed record JoinTicketIdentity(
    Guid Subject,
    DateTimeOffset IssuedAt,
    DateTimeOffset ExpiresAt,
    ReadOnlyMemory<byte> Claims
);
#endif
