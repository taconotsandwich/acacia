namespace Acacia.Engine;

[AttributeUsage(
    AttributeTargets.Field | AttributeTargets.Class,
    AllowMultiple = true,
    Inherited = false)]
public sealed class RenamedFromAttribute : Attribute
{
    public RenamedFromAttribute(string oldName) => OldName = oldName;

    public string OldName { get; }
}
