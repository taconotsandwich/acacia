namespace Acacia.Engine.Tests;

internal sealed class NativeFfiLibraryLocation
{
    internal NativeFfiLibraryLocation(
        string? selectedPath,
        IEnumerable<string> attemptedPaths)
    {
        SelectedPath = selectedPath;
        AttemptedPaths = attemptedPaths.ToArray();
    }

    internal string? SelectedPath { get; }

    internal IReadOnlyList<string> AttemptedPaths { get; }
}
