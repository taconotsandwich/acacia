namespace Acacia.Engine;

internal readonly record struct ScriptPreparedPlanRecord(
    ulong DigestLow,
    ulong DigestHigh,
    uint AdoptedOffset,
    uint AdoptedCount,
    uint RetiredOffset,
    uint RetiredCount
);
