// Engine-shipped networking attributes. The source generator recognizes these
// canonical Acacia.Engine attributes; user projects should not redeclare local
// compatibility copies.

namespace Acacia.Engine.Networking;

/// <summary>
/// Class-level: this AcaciaScript runs only on the server. Lifecycle
/// callbacks (Start / Update / OnDestroy) are masked on clients.
/// </summary>
[AttributeUsage(AttributeTargets.Class, AllowMultiple = false, Inherited = false)]
[NoRustTwin("Rust declares no server-only attribute.")]
public sealed class ServerOnlyAttribute : Attribute { }
