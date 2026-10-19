using Acacia.Editor.Assets;
using Acacia.Editor.Inspection;
using Acacia.Editor.World;
using Acacia.Engine;

namespace Acacia.Editor.Undo;

public enum EditorOperationKind
{
    CreateNode,
    DeleteNode,
    RenameNode,
    ReparentNode,
    ReorderNode,
    SetNodeEnabled,
    SetTransform2D,
    SetTransform3D,
    AttachComponent,
    RemoveComponent,
    SetProperty,
    ImportAsset,
    ReimportAsset,
    RenameAsset,
    MoveAsset,
    DeleteAsset,
    CreateFolder,
    DeleteFolder,
    SetAssetLabels,
    Custom,
}

/// <summary>Base type for persistent editor mutations.</summary>
public abstract record EditorOperation(string Label)
{
    public abstract EditorOperationKind Kind { get; }
}

public sealed record CreateNodeOperation(
    string Label,
    NodeCreateOptions Options) : EditorOperation(Label)
{
    public override EditorOperationKind Kind => EditorOperationKind.CreateNode;
}

public sealed record DeleteNodeOperation(
    string Label,
    NodeRef Node,
    NodeDeleteOptions Options) : EditorOperation(Label)
{
    public override EditorOperationKind Kind => EditorOperationKind.DeleteNode;
}

public sealed record RenameNodeOperation(
    string Label,
    NodeRef Node,
    string PreviousName,
    string NewName) : EditorOperation(Label)
{
    public override EditorOperationKind Kind => EditorOperationKind.RenameNode;
}

public sealed record ReparentNodeOperation(
    string Label,
    NodeRef Node,
    NodeRef? PreviousParent,
    NodeRef? NewParent,
    ReparentOptions Options) : EditorOperation(Label)
{
    public override EditorOperationKind Kind => EditorOperationKind.ReparentNode;
}

public sealed record ReorderNodeOperation(
    string Label,
    NodeRef Node,
    int PreviousSiblingIndex,
    int NewSiblingIndex) : EditorOperation(Label)
{
    public override EditorOperationKind Kind => EditorOperationKind.ReorderNode;
}

public sealed record SetNodeEnabledOperation(
    string Label,
    NodeRef Node,
    bool PreviousValue,
    bool NewValue) : EditorOperation(Label)
{
    public override EditorOperationKind Kind => EditorOperationKind.SetNodeEnabled;
}

public sealed record SetTransformOperation2D(
    string Label,
    NodeRef Node,
    EditorTransform2D PreviousValue,
    EditorTransform2D NewValue) : EditorOperation(Label)
{
    public override EditorOperationKind Kind => EditorOperationKind.SetTransform2D;
}

public sealed record SetTransformOperation3D(
    string Label,
    NodeRef Node,
    EditorTransform3D PreviousValue,
    EditorTransform3D NewValue) : EditorOperation(Label)
{
    public override EditorOperationKind Kind => EditorOperationKind.SetTransform3D;
}

public sealed record AttachComponentOperation(
    string Label,
    NodeRef Node,
    ComponentTypeRef ComponentType) : EditorOperation(Label)
{
    public override EditorOperationKind Kind => EditorOperationKind.AttachComponent;
}

public sealed record RemoveComponentOperation(
    string Label,
    NodeRef Node,
    ComponentTypeRef ComponentType) : EditorOperation(Label)
{
    public override EditorOperationKind Kind => EditorOperationKind.RemoveComponent;
}

public sealed record SetPropertyOperation(
    string Label,
    NodeRef Node,
    ComponentTypeRef ComponentType,
    PropertyPath Path,
    PropertyValue PreviousValue,
    PropertyValue NewValue) : EditorOperation(Label)
{
    public override EditorOperationKind Kind => EditorOperationKind.SetProperty;
}

public sealed record ImportAssetOperation(
    string Label,
    string SourcePath,
    AssetImportOptions Options) : EditorOperation(Label)
{
    public override EditorOperationKind Kind => EditorOperationKind.ImportAsset;
}

public sealed record ReimportAssetOperation(
    string Label,
    AssetId Asset) : EditorOperation(Label)
{
    public override EditorOperationKind Kind => EditorOperationKind.ReimportAsset;
}

public sealed record RenameAssetOperation(
    string Label,
    AssetId Asset,
    string PreviousName,
    string NewName) : EditorOperation(Label)
{
    public override EditorOperationKind Kind => EditorOperationKind.RenameAsset;
}

public sealed record MoveAssetOperation(
    string Label,
    AssetId Asset,
    string PreviousFolder,
    string NewFolder) : EditorOperation(Label)
{
    public override EditorOperationKind Kind => EditorOperationKind.MoveAsset;
}

public sealed record DeleteAssetOperation(
    string Label,
    AssetId Asset,
    string Path) : EditorOperation(Label)
{
    public override EditorOperationKind Kind => EditorOperationKind.DeleteAsset;
}

public sealed record CreateFolderOperation(
    string Label,
    string Parent,
    string Name) : EditorOperation(Label)
{
    public override EditorOperationKind Kind => EditorOperationKind.CreateFolder;
}

public sealed record DeleteFolderOperation(
    string Label,
    string Path) : EditorOperation(Label)
{
    public override EditorOperationKind Kind => EditorOperationKind.DeleteFolder;
}

public sealed record SetAssetLabelsOperation(
    string Label,
    AssetId Asset,
    IReadOnlyList<string> PreviousLabels,
    IReadOnlyList<string> NewLabels) : EditorOperation(Label)
{
    public override EditorOperationKind Kind => EditorOperationKind.SetAssetLabels;
}

public sealed record CustomEditorOperation(
    string Label,
    string ApplyCommandId,
    string RevertCommandId,
    IReadOnlyDictionary<string, string> Arguments) : EditorOperation(Label)
{
    public override EditorOperationKind Kind => EditorOperationKind.Custom;
}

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

/// <summary>Undo facade. Persistent editor changes should enter through this operation model.</summary>
public static class EditorUndo
{
    public static event Action? Changed;

    public static bool CanUndo => EditorApi.Invoke<bool>(EditorRoutes.UNDO_EDITOR_UNDO_CAN_UNDO);

    public static bool CanRedo => EditorApi.Invoke<bool>(EditorRoutes.UNDO_EDITOR_UNDO_CAN_REDO);

    public static string? NextUndoLabel => EditorApi.Invoke<string?>(EditorRoutes.UNDO_EDITOR_UNDO_NEXT_UNDO_LABEL);

    public static string? NextRedoLabel => EditorApi.Invoke<string?>(EditorRoutes.UNDO_EDITOR_UNDO_NEXT_REDO_LABEL);

    /// <summary>
    /// Open an undo operation scope: every journaled edit until its matching
    /// end lands in one undo step under <paramref name="label"/>. Scopes nest,
    /// and only the outermost one makes the step. Undo and redo are refused
    /// while a scope is open.
    /// </summary>
    public static OperationScope BeginOperationScope(string label) =>
        new(
            EditorApi.Invoke<ulong>(EditorRoutes.UNDO_EDITOR_UNDO_BEGIN_OPERATION_SCOPE, EditorApi.Arg("label", label)),
            label);

    /// <summary>
    /// End <paramref name="scope"/>, which must be the innermost open scope.
    /// Ending a scope twice is an error.
    /// </summary>
    public static void EndOperationScope(OperationScope scope) =>
        EditorApi.Invoke(EditorRoutes.UNDO_EDITOR_UNDO_END_OPERATION_SCOPE, EditorApi.Arg("id", scope?.Id));

    public static void Execute(EditorOperation operation) =>
        EditorApi.Invoke(EditorRoutes.UNDO_EDITOR_UNDO_EXECUTE, EditorApi.Arg("operation", operation));

    public static void Record(EditorOperation operation) =>
        EditorApi.Invoke(EditorRoutes.UNDO_EDITOR_UNDO_RECORD, EditorApi.Arg("operation", operation));

    public static void Undo() =>
        EditorApi.Invoke(EditorRoutes.UNDO_EDITOR_UNDO_UNDO);

    public static void Redo() =>
        EditorApi.Invoke(EditorRoutes.UNDO_EDITOR_UNDO_REDO);

    public static void Clear() =>
        EditorApi.Invoke(EditorRoutes.UNDO_EDITOR_UNDO_CLEAR);

    internal static void RaiseChanged() => Changed?.Invoke();
}
