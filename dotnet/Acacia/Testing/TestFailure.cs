namespace Acacia.Testing;

public sealed class TestFailure : Exception
{
    public TestFailure(
        string message,
        string? expected = null,
        string? actual = null,
        string sourceFile = "",
        int sourceLine = 0
    )
        : base(message)
    {
        Expected = expected;
        Actual = actual;
        SourceFile = sourceFile;
        SourceLine = sourceLine;
    }

    public string? Expected { get; }
    public string? Actual { get; }
    public string SourceFile { get; }
    public int SourceLine { get; }
}
