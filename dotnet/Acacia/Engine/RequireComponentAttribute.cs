namespace Acacia.Engine;

/// <summary>
/// When placed on an AcaciaScript subclass, names a script or native
/// component the entity must also hold. Attaching the script, in the editor
/// or at runtime, adds whatever is missing with its defaults, in the same undo
/// step in the editor; a native component already present satisfies it. The
/// editor refuses to remove a script or component while something on the
/// same entity still requires it. Multiple attributes may be applied to
/// require several components, and a subclass inherits the requirements of
/// its base classes.
/// </summary>
[AttributeUsage(AttributeTargets.Class, AllowMultiple = true, Inherited = true)]
[NoRustTwin("Rust spells this as the requires argument of the script attribute.")]
public sealed class RequireComponentAttribute : Attribute
{
    /// <summary>The component type that must be present on the entity.</summary>
    public Type ComponentType { get; }

    /// <summary>Creates a new RequireComponent attribute for the given type.</summary>
    public RequireComponentAttribute(Type componentType) => ComponentType = componentType;
}
