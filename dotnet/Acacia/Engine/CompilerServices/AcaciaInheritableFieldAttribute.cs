using System.ComponentModel;

namespace Acacia.Engine.CompilerServices;

/// <summary>
/// Emitted by the source generator for each serialized field a public, unsealed script
/// declares, so scripts deriving from it in another assembly can lay the field out.
/// </summary>
/// <remarks>
/// Weaving replaces the field with a same-named property that reads the script's ECS field
/// blob, and metadata carries no initializer. The attribute keeps what the deriving
/// assembly's generator would otherwise lose: the field's position in the blob among the
/// fields of <see cref="DeclaringType"/>, and its defaults.
/// </remarks>
[AttributeUsage(AttributeTargets.Assembly, AllowMultiple = true, Inherited = false)]
[EditorBrowsable(EditorBrowsableState.Never)]
[NoRustTwin("The C# weaver and source generator read this marker; Rust has no weaver.")]
public sealed class AcaciaInheritableFieldAttribute : Attribute
{
    public Type DeclaringType { get; }

    public string Name { get; }

    public int Order { get; }

    public bool HasInitializer { get; }

    public string DefaultValueJson { get; }

    public string? DescriptorDefaultValueJson { get; }

    public AcaciaInheritableFieldAttribute(
        Type declaringType,
        string name,
        int order,
        bool hasInitializer,
        string defaultValueJson,
        string? descriptorDefaultValueJson
    )
    {
        DeclaringType = declaringType ?? throw new ArgumentNullException(nameof(declaringType));
        Name = name ?? throw new ArgumentNullException(nameof(name));
        Order = order;
        HasInitializer = hasInitializer;
        DefaultValueJson = defaultValueJson ?? throw new ArgumentNullException(nameof(defaultValueJson));
        DescriptorDefaultValueJson = descriptorDefaultValueJson;
    }
}
