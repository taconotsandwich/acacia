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
