namespace Acacia.Testing;

[AttributeUsage(AttributeTargets.Method, AllowMultiple = true)]
[NoRustTwin("Read by the C# test source generator; Rust tests state coverage another way.")]
public sealed class CoversAttribute(string contract) : Attribute
{
    public string Contract { get; } = contract;
}
