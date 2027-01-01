using System.ComponentModel;

namespace Acacia.Editor.CompilerServices;

/// <summary>Base of the class the source generator emits for an editor assembly.</summary>
[EditorBrowsable(EditorBrowsableState.Never)]
public abstract class EditorDeclarationSource
{
    public abstract void Declare(EditorDeclarationTable table);
}
