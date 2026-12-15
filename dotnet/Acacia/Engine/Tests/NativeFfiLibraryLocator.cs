namespace Acacia.Engine.Tests;

internal static class NativeFfiLibraryLocator
{
    // The test project stages the runtime library beside this assembly out of the
    // directory the harness dictates, so that staged copy is the only candidate:
    // searching for another one would load a library no step declared.
    internal static NativeFfiLibraryLocation Locate(
        string assemblyDirectory,
        string libraryFileName,
        Func<string, bool> fileExists)
    {
        string staged = Path.Combine(
            Path.GetFullPath(assemblyDirectory),
            libraryFileName);
        return new NativeFfiLibraryLocation(
            fileExists(staged) ? staged : null,
            [staged]);
    }
}
