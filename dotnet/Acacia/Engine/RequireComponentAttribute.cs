namespace Acacia.Engine;

/// <summary>
/// When placed on an AcaciaScript subclass, ensures that the specified
/// component type is automatically added to the entity when the behaviour
/// is attached (if not already present). Multiple attributes may be applied
/// to require several components.
/// </summary>
[AttributeUsage(AttributeTargets.Class, AllowMultiple = true, Inherited = true)]
public class RequireComponentAttribute : Attribute
{
    /// <summary>The component type that must be present on the entity.</summary>
    public Type ComponentType { get; }

    /// <summary>Creates a new RequireComponent attribute for the given type.</summary>
    public RequireComponentAttribute(Type componentType) => ComponentType = componentType;
}
