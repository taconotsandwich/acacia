namespace Acacia.Testing;

[AttributeUsage(AttributeTargets.Assembly)]
[NoRustTwin("Read by the C# test source generator; Rust tests have no module attribute.")]
public sealed class TestModuleAttribute(Type moduleType) : Attribute
{
    public Type ModuleType { get; } = moduleType;
}
