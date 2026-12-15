using System.Linq;
using Microsoft.CodeAnalysis;

namespace Acacia.SourceGenerator
{
    /// <summary>
    /// Whether the compilation is a dedicated server build. The build defines ACACIA_SERVER when it
    /// compiles a game for a server, whose engine assembly leaves out the managed sources of every
    /// package without server features.
    /// </summary>
    internal static class ServerBuild
    {
        internal const string Define = "ACACIA_SERVER";

        internal static IncrementalValueProvider<bool> Provider(IncrementalGeneratorInitializationContext context) =>
            context.ParseOptionsProvider.Select(
                static (options, _) => options.PreprocessorSymbolNames.Contains(Define)
            );
    }
}
