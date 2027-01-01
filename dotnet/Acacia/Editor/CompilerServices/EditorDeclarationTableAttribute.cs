using System.ComponentModel;

namespace Acacia.Editor.CompilerServices;

/// <summary>Names the generated declaration source of an editor assembly.</summary>
[EditorBrowsable(EditorBrowsableState.Never)]
[AttributeUsage(AttributeTargets.Assembly, AllowMultiple = false)]
[NoRustTwin("Written by the C# source generator for editor tables; scripts never apply it.")]
public sealed class EditorDeclarationTableAttribute : Attribute
{
    public EditorDeclarationTableAttribute(Type source) => Source = source;

    public Type Source { get; }
}
