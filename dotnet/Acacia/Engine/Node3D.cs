namespace Acacia.Engine;

/// <summary>A live 3D node. Only 3D nodes expose a 3D transform.</summary>
public sealed class Node3D : Node
{
    internal Node3D(Entity entity)
        : base(entity)
    {
    }

    /// <summary>The 3D transform attached to this node.</summary>
    public Transform3D Transform3D => Require<Transform3D>();
}
