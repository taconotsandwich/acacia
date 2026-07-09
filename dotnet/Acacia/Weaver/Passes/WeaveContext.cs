using System.Collections.Generic;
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

    /// <summary>
    /// Non-fatal diagnostics a pass wants surfaced to the build log. Used by the
    /// import facade pass to loudly report registration surface it cannot yet
    /// synthesize (serialized-field sync and data-asset registration depend on
    /// cross-assembly field maps that a later stage introduces). The driver
    /// forwards these into <see cref="WeaveResult.Diagnostics"/> so the CLI can
    /// emit them as canonical MSBuild warnings rather than swallow them.
    /// </summary>
    public IList<string> Diagnostics { get; } = new List<string>();
}
