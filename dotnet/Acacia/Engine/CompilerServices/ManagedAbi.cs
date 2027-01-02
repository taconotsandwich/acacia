using System.ComponentModel;

namespace Acacia.Engine.CompilerServices;

/// <summary>
/// The managed half of the native handshake. The ABI version occupies the low
/// 16 bits and the host capability flags the bits above it, so a player build
/// still reports a bare version number.
/// </summary>
[EditorBrowsable(EditorBrowsableState.Never)]
[NoRustTwin("Generated or woven code calls this; Rust has no generator or weaver.")]
public static class ManagedAbi
{
    /// <summary>Version of the managed ABI this build speaks.</summary>
    public static int Version => 0;

    /// <summary>
    /// Set by a build compiled with <c>-p:AcaciaEditor=true</c>, which carries
    /// the editor-only surface (<c>ReloadBridge</c> and the gameplay assembly
    /// hot-plug entry points) that editor play drives.
    /// </summary>
    public static int EditorCapability => 1 << 16;

    /// <summary>
    /// The handshake value this build reports to the native host. It is a
    /// property rather than a constant because the generated bootstrap of a
    /// game assembly forwards it: the value has to describe the engine
    /// assembly loaded at runtime, and the compiler bakes constants into the
    /// referencing assembly at its own compile time.
    /// </summary>
    public static int Handshake =>
#if ACACIA_EDITOR
        Version | EditorCapability;
#else
        Version;
#endif
}
