using System.ComponentModel;

namespace Acacia.Engine.CompilerServices;

/// <summary>
/// Injected by the Acacia IL weaver onto every game assembly it processes.
/// </summary>
/// <remarks>
/// The presence of this assembly-level attribute is the weaver's idempotency
/// marker: an assembly that already carries it is treated as a no-op, so an
/// incremental MSBuild rebuild that re-runs the weave target does not
/// double-process it. The recorded <see cref="Version"/> is the weaver format
/// version, so a mismatch between a shipped assembly and the engine that loads
/// it is detectable rather than silently wrong. Game assemblies always
/// reference <c>Acacia.Engine</c>, so defining the marker here (rather than
/// synthesizing a fresh attribute type into every target assembly) keeps a
/// single, shared definition.
/// </remarks>
[AttributeUsage(AttributeTargets.Assembly, AllowMultiple = false, Inherited = false)]
[EditorBrowsable(EditorBrowsableState.Never)]
[NoRustTwin("The C# weaver and source generator read this marker; Rust has no weaver.")]
public sealed class AcaciaWeavedAttribute : Attribute
{
    /// <summary>Weaver format version stamped into the assembly at weave time.</summary>
    public int Version { get; }

    /// <summary>Records the weaver format version applied to this assembly.</summary>
    /// <param name="version">The weaver format version.</param>
    public AcaciaWeavedAttribute(int version) => Version = version;
}
