
namespace Acacia.Engine;

internal readonly record struct ScriptCommitBodyRecord(
    ulong PlanDigestLow,
    ulong PlanDigestHigh,
    ulong RetirementDigestLow,
    ulong RetirementDigestHigh,
    uint HandlesOffset,
    uint HandleCount,
    uint ValidatedRetiredCount,
    uint Flags);
