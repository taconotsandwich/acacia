using System.Collections.Immutable;
using Microsoft.CodeAnalysis;

namespace Acacia.Engine.Tests;

/// <summary>
/// One metadata reference per trusted platform assembly, made once per test process.
/// Making a reference reads its whole file, and a compilation binds new assembly symbols
/// for reference objects it has not seen, so compilations that share these objects
/// share the platform's symbols instead of reading and binding it again.
/// </summary>
internal static class TrustedPlatformReferences
{
    internal static ImmutableArray<PortableExecutableReference> All { get; } = Create();

    /// <summary>The platform references except the assemblies whose file name starts with <c>Acacia.</c>.</summary>
    internal static IEnumerable<PortableExecutableReference> WithoutAcacia() =>
        All.Where(reference => !Path.GetFileName(reference.FilePath!).StartsWith("Acacia.", StringComparison.Ordinal));

    private static ImmutableArray<PortableExecutableReference> Create()
    {
        string? trustedPlatformAssemblies = (string?)AppContext.GetData("TRUSTED_PLATFORM_ASSEMBLIES");
        if (string.IsNullOrWhiteSpace(trustedPlatformAssemblies))
            throw new InvalidOperationException("Trusted platform assemblies are unavailable.");
        return trustedPlatformAssemblies
            .Split(Path.PathSeparator)
            .Select(path => MetadataReference.CreateFromFile(path))
            .ToImmutableArray();
    }
}
