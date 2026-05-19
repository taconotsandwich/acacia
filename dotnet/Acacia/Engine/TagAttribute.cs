namespace Acacia.Engine;

/// <summary>Assigns a named tag to an entity class for identification and querying.</summary>
[AttributeUsage(AttributeTargets.Class)]
public sealed class TagAttribute : Attribute
{
    /// <summary>Tag name assigned to the entity.</summary>
    public string Name { get; }
    /// <summary>Creates a tag attribute with the specified name.</summary>
    public TagAttribute(string name) => Name = name;
}
