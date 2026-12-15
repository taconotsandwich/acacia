namespace Acacia.Testing;

public sealed record TestDescriptor(
    string Id,
    string Name,
    string SourceFile,
    int SourceLine,
    TestOptions Options,
    string[] Covers,
    object?[] Parameters
);
