using System.ComponentModel;

namespace Acacia.Engine.CompilerServices;

/// <summary>
/// Weaver-internal read cache for one woven string field. The IL field weaver
/// adds a single private field of this type per woven string field and threads
/// it by reference into <see cref="AcaciaScript.ReadStringField"/> and
/// <see cref="AcaciaScript.WriteStringField"/>.
/// </summary>
/// <remarks>
/// It is <c>public</c> only because a woven private field on a game-assembly
/// subclass must name a type the game assembly can reference; it is never part
/// of the authored API surface and its members are engine-internal. The default
/// value (<c>HasValue == false</c>) is the correct un-cached initial state, so a
/// freshly constructed script needs no explicit initialization.
/// </remarks>
[EditorBrowsable(EditorBrowsableState.Never)]
[NoRustTwin("Generated or woven code calls this; Rust has no generator or weaver.")]
public struct ScriptStringFieldCache
{
    /// <summary>The last materialised value; valid only while <see cref="HasValue"/> is true.</summary>
    internal string? Value;

    /// <summary>The native change stamp the cached <see cref="Value"/> was materialised at.</summary>
    internal ulong Version;

    /// <summary>Whether <see cref="Value"/> and <see cref="Version"/> hold a cached read.</summary>
    internal bool HasValue;
}
