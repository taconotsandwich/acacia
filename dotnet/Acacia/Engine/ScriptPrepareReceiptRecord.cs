
namespace Acacia.Engine;

internal readonly record struct ScriptPrepareReceiptRecord(
    ulong DigestLow,
    ulong DigestHigh,
    uint FetchBytes,
    uint AdoptedCount,
    uint RetiredCount,
    ScriptPrepareReceiptFlags Flags,
    ulong ExpirySerial,
    ulong PredictedOwnerRevision);
