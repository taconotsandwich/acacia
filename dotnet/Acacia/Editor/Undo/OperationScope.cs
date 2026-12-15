using Acacia.Editor.Inspection;
using Acacia.Editor.World;
using Acacia.Engine;

namespace Acacia.Editor.Undo;

/// <summary>
/// An open undo operation scope. Every journaled edit until it ends lands in
/// one undo step under <see cref="Label"/>; disposing it ends it.
/// </summary>
public sealed class OperationScope : IDisposable
{
    internal OperationScope(ulong id, string label)
    {
        Id = id;
        Label = label;
    }

    /// <summary>The id the editor gave the scope when it began.</summary>
    public ulong Id { get; }

    public string Label { get; }

    public void Dispose() => EditorUndo.EndOperationScope(this);
}
