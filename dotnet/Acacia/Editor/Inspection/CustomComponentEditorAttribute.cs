namespace Acacia.Editor.Inspection;

/// <summary>Declares the target and multi-edit capability of a <see cref="ComponentEditor"/>.</summary>
[AttributeUsage(AttributeTargets.Class, AllowMultiple = false, Inherited = false)]
public sealed class CustomComponentEditorAttribute : Attribute
{
    /// <summary>Targets a C# <see cref="Acacia.Engine.AcaciaScript"/> type.</summary>
    public CustomComponentEditorAttribute(Type scriptType) => ScriptType = scriptType;

    /// <summary>The C# <see cref="Acacia.Engine.AcaciaScript"/> type this editor targets.</summary>
    public Type ScriptType { get; }

    /// <summary>Whether the editor builds its GUI when multiple selected nodes share the component.</summary>
    public bool SupportsMultiEdit { get; init; }
}
