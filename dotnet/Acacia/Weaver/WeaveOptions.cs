namespace Acacia.Weaver;

/// <summary>
/// Inputs to a single weave of one assembly.
/// </summary>
/// <param name="AssemblyPath">
/// Path to the compiled game assembly to rewrite in place. Its PDB, if present
/// next to it or embedded, is read and rewritten alongside it.
/// </param>
/// <param name="ReferencePaths">
/// Full paths to the implementation reference assemblies the target was compiled
/// against (MSBuild <c>@(ReferencePath)</c>). Their containing directories seed
/// the Cecil assembly resolver; directory probing alone is never relied upon.
/// </param>
/// <param name="Import">
/// When <c>true</c>, the target is a prebuilt game library referenced by an
/// Acacia project that never passed through the source generator (no facade, no
/// registration). The weaver additionally runs <see cref="Passes.ImportFacadePass"/>
/// to IL-synthesize the per-assembly <c>AcaciaGeneratedModule</c> facade and its
/// script registration so the entry assembly discovers and drives it exactly as
/// it would a source-built library. When <c>false</c> (the default), only the
/// marker (and later stages' field passes) run, matching a compile-time weave of
/// an assembly the source generator already processed.
/// </param>
public sealed record WeaveOptions(
    string AssemblyPath,
    IReadOnlyList<string> ReferencePaths,
    bool Import = false);
