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
public sealed record WeaveOptions(string AssemblyPath, IReadOnlyList<string> ReferencePaths);
