// Engine-shipped networking attributes. The source generator recognizes these
// canonical Acacia.Engine attributes; user projects should not redeclare local
// compatibility copies.

namespace Acacia.Engine.Networking;

/// <summary>
/// Method-level: this method must only execute on the server. Calling it
/// on a client logs a warning and is otherwise a no-op.
/// </summary>
[AttributeUsage(AttributeTargets.Method, AllowMultiple = false, Inherited = false)]
[NoRustTwin("Rust declares no server attribute for C# members.")]
public sealed class ServerAttribute : Attribute { }
