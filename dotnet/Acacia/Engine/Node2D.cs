namespace Acacia.Engine;

public sealed class Node2D : Node
{
    internal Node2D(Entity entity)
        : base(entity)
    {
    }

    /// <summary>The 2D transform attached to this node.</summary>
    public Transform2D Transform2D => Require<Transform2D>();
}
