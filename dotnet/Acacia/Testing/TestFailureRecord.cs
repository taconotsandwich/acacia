namespace Acacia.Testing;

internal sealed record TestFailureRecord(
    string Kind,
    string Message,
    string? Expected = null,
    string? Actual = null,
    string? SourceFile = null,
    int SourceLine = 0,
    ulong Frame = 0,
    ulong FixedTick = 0
);
