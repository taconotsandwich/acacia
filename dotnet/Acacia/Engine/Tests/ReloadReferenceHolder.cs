using Acacia.Engine.Cameras3D;
using Acacia.Engine.Rendering;
using Acacia.Engine.Rendering3D;

namespace Acacia.Engine.Tests;

// A script with each reference kind. The node and component references are woven fixed
// fields, so the reload tree holds only the bare asset.
internal partial class ReloadReferenceHolder : AcaciaScript
{
#pragma warning disable CS0649 // Native-backed: the engine binds them, nothing here assigns them.
    public Node? TargetNode;
    public Camera3D? TargetCamera;
#pragma warning restore CS0649
    public TextureAsset? Icon;
}
