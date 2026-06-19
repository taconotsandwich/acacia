using Acacia.Editor.Assets;
using Acacia.Editor.Inspection;
using Acacia.Editor.World;
using Acacia.Engine;
using Acacia.UI;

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
    SetUiText,
    SetUiAttribute,
    SetUiStyle,
    AddUiClass,
    RemoveUiClass,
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

public sealed record SetTransform2DOperation(
    string Label,
    NodeRef Node,
    EditorTransform2D PreviousValue,
    EditorTransform2D NewValue) : EditorOperation(Label)
{
    public override EditorOperationKind Kind => EditorOperationKind.SetTransform2D;
}

public sealed record SetTransform3DOperation(
    string Label,
    NodeRef Node,
    EditorTransform PreviousValue,
    EditorTransform NewValue) : EditorOperation(Label)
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

public sealed record SetUiTextOperation(
    string Label,
    VisualElement Element,
    string PreviousText,
    string NewText) : EditorOperation(Label)
{
    public override EditorOperationKind Kind => EditorOperationKind.SetUiText;
}

public sealed record SetUiAttributeOperation(
    string Label,
    VisualElement Element,
    string Name,
    string? PreviousValue,
    string? NewValue) : EditorOperation(Label)
{
    public override EditorOperationKind Kind => EditorOperationKind.SetUiAttribute;
}

public sealed record SetUiStyleOperation(
    string Label,
    VisualElement Element,
    string Property,
    string? PreviousValue,
    string? NewValue) : EditorOperation(Label)
{
    public override EditorOperationKind Kind => EditorOperationKind.SetUiStyle;
}

public sealed record AddUiClassOperation(
    string Label,
    VisualElement Element,
    string ClassName) : EditorOperation(Label)
{
    public override EditorOperationKind Kind => EditorOperationKind.AddUiClass;
}

public sealed record RemoveUiClassOperation(
    string Label,
    VisualElement Element,
    string ClassName) : EditorOperation(Label)
{
    public override EditorOperationKind Kind => EditorOperationKind.RemoveUiClass;
}

public sealed record CustomEditorOperation(
    string Label,
    string ApplyCommandId,
    string RevertCommandId,
    IReadOnlyDictionary<string, string> Arguments) : EditorOperation(Label)
{
    public override EditorOperationKind Kind => EditorOperationKind.Custom;
}

public sealed class OperationScope : IDisposable
{
    internal OperationScope(string label)
    {
        Label = label;
    }

    public string Label { get; }

    public void Dispose() => EditorUndo.EndOperationScope(this);
}

/// <summary>Undo facade. Persistent editor changes should enter through this operation model.</summary>
public static class EditorUndo
{
    public static event Action? Changed;

    public static bool CanUndo => EditorApi.NotReady<bool>();

    public static bool CanRedo => EditorApi.NotReady<bool>();

    public static string? NextUndoLabel => EditorApi.NotReady<string?>();

    public static string? NextRedoLabel => EditorApi.NotReady<string?>();

    public static OperationScope BeginOperationScope(string label) =>
        EditorApi.NotReady<OperationScope>(EditorApi.Arg("label", label));

    public static void EndOperationScope(OperationScope scope) =>
        EditorApi.NotReady(EditorApi.Arg("scope", scope));

    public static void Execute(EditorOperation operation) =>
        EditorApi.NotReady(EditorApi.Arg("operation", operation));

    public static void Record(EditorOperation operation) =>
        EditorApi.NotReady(EditorApi.Arg("operation", operation));

    public static void Undo() =>
        EditorApi.NotReady();

    public static void Redo() =>
        EditorApi.NotReady();

    public static void Clear() =>
        EditorApi.NotReady();

    internal static void RaiseChanged() => Changed?.Invoke();
}
