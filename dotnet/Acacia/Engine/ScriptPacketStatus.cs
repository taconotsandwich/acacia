
namespace Acacia.Engine;

internal enum ScriptPacketStatus : uint
{
    Ok = 0,
    InvalidPacket = 1,
    AbiMismatch = 2,
    BufferTooSmall = 3,
    LimitExceeded = 4,
    NotFound = 5,
    IdentityMismatch = 6,
    RevisionConflict = 7,
    TransactionNotFound = 8,
    TransactionState = 9,
    HandleRejected = 10,
    AccessViolation = 11,
    Internal = 12,
    FatalManaged = 13,
}
