namespace Acacia.Testing;

[AttributeUsage(AttributeTargets.Method, AllowMultiple = true)]
[NoRustTwin("Read by the C# test source generator; Rust marks tests with acacia_test.")]
public sealed class TestCaseAttribute(params object?[] arguments) : Attribute
{
    public object?[] Arguments { get; } = arguments;
}
