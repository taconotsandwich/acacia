
namespace Acacia.Engine;

internal readonly record struct ScriptPacketHeader(
    ScriptPacketOpcode Opcode,
    ScriptPacketFlags Flags,
    ScriptPacketStatus Status,
    uint UsedBytes,
    uint RequiredBytes,
    uint RecordCount,
    uint RecordsOffset,
    uint PayloadOffset,
    uint PayloadLength,
    ulong RequestId,
    ulong TransactionId,
    ulong StorageEpoch);
