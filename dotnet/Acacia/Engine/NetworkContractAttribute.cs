// Engine-shipped networking attributes. The source generator recognizes these
// canonical Acacia.Engine attributes; user projects should not redeclare local
// compatibility copies.

namespace Acacia.Engine;

[AttributeUsage(AttributeTargets.Class, AllowMultiple = false, Inherited = false)]
public sealed class NetworkContractAttribute(string name) : Attribute
{
    public string Name { get; } = name;
}
