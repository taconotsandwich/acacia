using System.Runtime.CompilerServices;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// Checked-in serialization fixtures. Byte fixtures live in
/// <c>testdata/serialization/</c> at the repository root, where the Rust suites
/// read the same files; generator snapshots live in <c>GeneratorSnapshots/</c>
/// beside this project. A difference is a format change: regenerate with
/// <c>ACACIA_UPDATE_SERIALIZATION_FIXTURES=1</c> (bytes) or
/// <c>ACACIA_UPDATE_GENERATOR_SNAPSHOTS=1</c> (generated source) only when the
/// change is intended.
/// </summary>
internal static class SerializationFixtures
{
    internal const string UpdateBytesVariable = "ACACIA_UPDATE_SERIALIZATION_FIXTURES";
    internal const string UpdateSnapshotsVariable = "ACACIA_UPDATE_GENERATOR_SNAPSHOTS";

    /// <summary>The fixture at <paramref name="relativePath"/> under <c>testdata/serialization</c>.</summary>
    internal static byte[] Read(string relativePath)
    {
        string path = BytesPath(relativePath);
        Assert.True(File.Exists(path), $"Missing fixture {path}; run with {UpdateBytesVariable}=1.");
        return File.ReadAllBytes(path);
    }

    /// <summary>
    /// Asserts <paramref name="actual"/> equals the fixture, writing it first when
    /// <see cref="UpdateBytesVariable"/> is set, and returns the fixture bytes.
    /// </summary>
    internal static byte[] AssertBytes(string relativePath, byte[] actual)
    {
        string path = BytesPath(relativePath);
        if (System.Environment.GetEnvironmentVariable(UpdateBytesVariable) == "1")
        {
            Directory.CreateDirectory(Path.GetDirectoryName(path)!);
            File.WriteAllBytes(path, actual);
        }

        return AssertShared(relativePath, actual);
    }

    /// <summary>
    /// Asserts <paramref name="actual"/> equals a fixture another suite authors
    /// (never written from here), and returns the fixture bytes.
    /// </summary>
    internal static byte[] AssertShared(string relativePath, byte[] actual)
    {
        byte[] expected = Read(relativePath);
        Assert.Equal(Convert.ToHexString(expected), Convert.ToHexString(actual));
        return expected;
    }

    /// <summary>Asserts generated text equals its snapshot under <c>GeneratorSnapshots/</c>.</summary>
    internal static void AssertSnapshot(string relativePath, string actual)
    {
        actual = actual.ReplaceLineEndings("\n");
        string path = Path.Combine(TestsDirectory(), "GeneratorSnapshots", relativePath);
        if (System.Environment.GetEnvironmentVariable(UpdateSnapshotsVariable) == "1")
        {
            Directory.CreateDirectory(Path.GetDirectoryName(path)!);
            File.WriteAllText(path, actual);
            return;
        }

        Assert.True(File.Exists(path), $"Missing generator snapshot {path}; run with {UpdateSnapshotsVariable}=1.");
        Assert.Equal(File.ReadAllText(path).ReplaceLineEndings("\n"), actual);
    }

    /// <summary>The checked-in file at <paramref name="relativePath"/> from the repository root.</summary>
    internal static string RepositoryPath(string relativePath) =>
        Path.GetFullPath(Path.Combine(TestsDirectory(), "..", "..", "..", "..", relativePath));

    private static string BytesPath(string relativePath) =>
        Path.GetFullPath(
            Path.Combine(TestsDirectory(), "..", "..", "..", "..", "testdata", "serialization", relativePath)
        );

    private static string TestsDirectory([CallerFilePath] string sourceFile = "")
    {
        string directory = Path.GetDirectoryName(sourceFile)!;
        if (File.Exists(Path.Combine(directory, "Acacia.Engine.Tests.csproj")))
            return directory;

        throw new DirectoryNotFoundException($"Could not locate Acacia.Engine.Tests.csproj beside '{sourceFile}'.");
    }
}
