using Mono.Cecil;

namespace Acacia.Weaver.Passes;

/// <summary>
/// Shared state handed to every <see cref="IWeaverPass"/> for one assembly.
/// </summary>
public sealed class WeaveContext
{
    public WeaveContext(ModuleDefinition module, int weaverVersion)
    {
        Module = module;
        WeaverVersion = weaverVersion;
    }

    /// <summary>The main module of the assembly being rewritten.</summary>
    public ModuleDefinition Module { get; }

    /// <summary>The assembly being rewritten.</summary>
    public AssemblyDefinition Assembly => Module.Assembly;

    /// <summary>The weaver format version to stamp into the marker.</summary>
    public int WeaverVersion { get; }
}
