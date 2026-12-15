using System.ComponentModel;

namespace Acacia.Editor;

/// <summary>Names the generated declaration source of an editor assembly.</summary>
[EditorBrowsable(EditorBrowsableState.Never)]
[AttributeUsage(AttributeTargets.Assembly, AllowMultiple = false)]
public sealed class EditorDeclarationTableAttribute : Attribute
{
    public EditorDeclarationTableAttribute(Type source) => Source = source;

    public Type Source { get; }
}
