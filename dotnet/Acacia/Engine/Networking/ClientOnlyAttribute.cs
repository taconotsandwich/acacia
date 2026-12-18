// Engine-shipped networking attributes. The source generator recognizes these
// canonical Acacia.Engine attributes; user projects should not redeclare local
// compatibility copies.

namespace Acacia.Engine.Networking;

/// <summary>
/// Class-level: this AcaciaScript runs only on clients.
/// </summary>
[AttributeUsage(AttributeTargets.Class, AllowMultiple = false, Inherited = false)]
[NoRustTwin("Rust declares no client-only attribute.")]
public sealed class ClientOnlyAttribute : Attribute { }
