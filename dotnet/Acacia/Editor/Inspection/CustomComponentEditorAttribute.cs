namespace Acacia.Editor.Inspection;

/// <summary>Declares the target and multi-edit capability of a <see cref="ComponentEditor"/>.</summary>
[AttributeUsage(AttributeTargets.Class, AllowMultiple = false, Inherited = false)]
public sealed class CustomComponentEditorAttribute : Attribute
{
    /// <summary>Targets a C# <see cref="Acacia.Engine.AcaciaScript"/> type.</summary>
    public CustomComponentEditorAttribute(Type scriptType) => ScriptType = scriptType;

    /// <summary>
    /// Targets an engine component or Rust script by descriptor key (see <see cref="ComponentTypes"/>).
    /// </summary>
    public CustomComponentEditorAttribute(string componentKey) => ComponentKey = componentKey;

    /// <summary>Target C# script type, or <see langword="null"/> when targeting a descriptor key.</summary>
    public Type? ScriptType { get; }

    /// <summary>Target descriptor key, or <see langword="null"/> when targeting a C# script type.</summary>
    public string? ComponentKey { get; }

    /// <summary>Whether the editor builds its GUI when multiple selected nodes share the component.</summary>
    public bool SupportsMultiEdit { get; init; }
}
