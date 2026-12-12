using System.Collections.Immutable;
using Microsoft.CodeAnalysis;

namespace Acacia.Engine.Tests;

/// <summary>
/// One metadata reference per assembly of the shared .NET runtime the test host runs on, made once
/// per test process. Making a reference reads its whole file, and a compilation binds new assembly
/// symbols for reference objects it has not seen, so compilations that share these objects share the
/// runtime's symbols instead of reading and binding it again.
/// </summary>
/// <remarks>
/// The trusted platform list also holds every assembly beside the test binary: Acacia.Engine,
/// Acacia.Editor, this test assembly, xunit and Roslyn. None of them is in this set. A compilation
/// adds each Acacia assembly it compiles against by name, so a stand-in a test emits under an Acacia
/// assembly's name never meets the real one.
/// </remarks>
internal static class TrustedPlatformReferences
{
    internal static ImmutableArray<PortableExecutableReference> Framework { get; } = Create();

    private static ImmutableArray<PortableExecutableReference> Create()
    {
        string? trustedPlatformAssemblies = (string?)AppContext.GetData("TRUSTED_PLATFORM_ASSEMBLIES");
        if (string.IsNullOrWhiteSpace(trustedPlatformAssemblies))
            throw new InvalidOperationException("Trusted platform assemblies are unavailable.");
        string runtimeDirectory = Path.GetDirectoryName(typeof(object).Assembly.Location)!;
        ImmutableArray<PortableExecutableReference> framework = trustedPlatformAssemblies
            .Split(Path.PathSeparator)
            .Where(path => string.Equals(Path.GetDirectoryName(path), runtimeDirectory, StringComparison.Ordinal))
            .Select(path => MetadataReference.CreateFromFile(path))
            .ToImmutableArray();
        if (framework.IsEmpty)
            throw new InvalidOperationException($"No trusted platform assembly is in {runtimeDirectory}.");
        return framework;
    }
}
