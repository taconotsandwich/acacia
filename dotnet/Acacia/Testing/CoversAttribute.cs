namespace Acacia.Testing;

[AttributeUsage(AttributeTargets.Method, AllowMultiple = true)]
public sealed class CoversAttribute(string contract) : Attribute
{
    public string Contract { get; } = contract;
}
