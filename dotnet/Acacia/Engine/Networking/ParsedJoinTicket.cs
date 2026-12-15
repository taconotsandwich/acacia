#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_NETWORKING

namespace Acacia.Engine.Networking;

internal readonly record struct ParsedJoinTicket(
    JoinTicketNonce Nonce,
    Guid Subject,
    long IssuedAt,
    long ExpiresAt,
    byte[] Claims
);
#endif
