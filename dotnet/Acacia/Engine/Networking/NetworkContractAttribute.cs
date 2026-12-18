// Engine-shipped networking attributes. The source generator recognizes these
// canonical Acacia.Engine attributes; user projects should not redeclare local
// compatibility copies.

namespace Acacia.Engine.Networking;

[AttributeUsage(AttributeTargets.Class, AllowMultiple = false, Inherited = false)]
[NoRustTwin("Rust spells this as the network_contract argument of the script attribute.")]
public sealed class NetworkContractAttribute(string name) : Attribute
{
    public string Name { get; } = name;
}
