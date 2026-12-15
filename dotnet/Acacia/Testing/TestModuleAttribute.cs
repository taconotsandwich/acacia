namespace Acacia.Testing;

[AttributeUsage(AttributeTargets.Assembly)]
public sealed class TestModuleAttribute(Type moduleType) : Attribute
{
    public Type ModuleType { get; } = moduleType;
}
