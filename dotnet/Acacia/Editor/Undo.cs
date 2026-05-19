using Acacia.Editor.Assets;
using Acacia.Editor.Inspection;
using Acacia.Editor.Scene;
using Acacia.Engine;

namespace Acacia.Editor.Undo;

public enum EditorOperationKind
{
    CreateEntity,
    DeleteEntity,
    RenameEntity,
    ReparentEntity,
    ReorderEntity,
    SetEntityActive,
    SetTransform,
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
}

/// <summary>Base type for persistent editor mutations.</summary>
public abstract record EditorOperation(string Label)
{
    public abstract EditorOperationKind Kind { get; }
}

public sealed record CreateEntityOperation(
    string Label,
    EntityCreateOptions Options) : EditorOperation(Label)
{
    public override EditorOperationKind Kind => EditorOperationKind.CreateEntity;
}

public sealed record DeleteEntityOperation(
    string Label,
    EntityRef Entity,
    EntityDeleteOptions Options) : EditorOperation(Label)
{
    public override EditorOperationKind Kind => EditorOperationKind.DeleteEntity;
}

public sealed record RenameEntityOperation(
    string Label,
    EntityRef Entity,
    string PreviousName,
    string NewName) : EditorOperation(Label)
{
    public override EditorOperationKind Kind => EditorOperationKind.RenameEntity;
}

public sealed record ReparentEntityOperation(
    string Label,
    EntityRef Entity,
    EntityRef? PreviousParent,
    EntityRef? NewParent,
    ReparentOptions Options) : EditorOperation(Label)
{
    public override EditorOperationKind Kind => EditorOperationKind.ReparentEntity;
}

public sealed record ReorderEntityOperation(
    string Label,
    EntityRef Entity,
    int PreviousSiblingIndex,
    int NewSiblingIndex) : EditorOperation(Label)
{
    public override EditorOperationKind Kind => EditorOperationKind.ReorderEntity;
}

public sealed record SetEntityActiveOperation(
    string Label,
    EntityRef Entity,
    bool PreviousValue,
    bool NewValue) : EditorOperation(Label)
{
    public override EditorOperationKind Kind => EditorOperationKind.SetEntityActive;
}

public sealed record SetTransformOperation(
    string Label,
    EntityRef Entity,
    EditorTransform PreviousValue,
    EditorTransform NewValue) : EditorOperation(Label)
{
    public override EditorOperationKind Kind => EditorOperationKind.SetTransform;
}

public sealed record AttachComponentOperation(
    string Label,
    EntityRef Entity,
    ComponentTypeRef ComponentType) : EditorOperation(Label)
{
    public override EditorOperationKind Kind => EditorOperationKind.AttachComponent;
}

public sealed record RemoveComponentOperation(
    string Label,
    EntityRef Entity,
    ComponentTypeRef ComponentType) : EditorOperation(Label)
{
    public override EditorOperationKind Kind => EditorOperationKind.RemoveComponent;
}

public sealed record SetPropertyOperation(
    string Label,
    EntityRef Entity,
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
    public static bool CanUndo => EditorApi.NotReady<bool>();

    public static bool CanRedo => EditorApi.NotReady<bool>();

    public static OperationScope BeginOperationScope(string label) =>
        EditorApi.NotReady<OperationScope>();

    public static void EndOperationScope(OperationScope scope) =>
        EditorApi.NotReady();

    public static void Execute(EditorOperation operation) =>
        EditorApi.NotReady();

    public static void Record(EditorOperation operation) =>
        EditorApi.NotReady();

    public static void Undo() =>
        EditorApi.NotReady();

    public static void Redo() =>
        EditorApi.NotReady();

    public static void Clear() =>
        EditorApi.NotReady();
}
