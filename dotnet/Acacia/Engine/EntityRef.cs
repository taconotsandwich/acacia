namespace Acacia.Engine;

/// <summary>
/// A lightweight reference to an entity in the ECS world.
/// </summary>
public readonly struct EntityRef : IEquatable<EntityRef>
{
    internal readonly Entity Inner;

    internal EntityRef(Entity inner) => Inner = inner;

    /// <summary>Check if this entity is still alive in the world.</summary>
    public bool IsAlive => EntityGuards.IsAlive(Inner);

    /// <summary>Try to wrap this entity as a Node. Returns false if the entity is dead or is raw ECS-only data.</summary>
    public bool TryGetNode(out Node? node)
    {
        node = global::Acacia.Engine.Node.TryFromEntity(Inner);
        return node != null;
    }

    /// <summary>Wrap this entity as a Node, or <c>null</c> if it is dead or ECS-only.</summary>
    public Node? Node
    {
        get
        {
            TryGetNode(out var node);
            return node;
        }
    }

    internal bool HasData<T>() where T : unmanaged => Ecs.HasData<T>(this);
    internal bool TryReadData<T>(out T value) where T : unmanaged => Ecs.TryReadData(this, out value);
    internal T ReadData<T>() where T : unmanaged => Ecs.ReadData<T>(this);
    internal void WriteData<T>(T value) where T : unmanaged => Ecs.WriteData(this, value);
    internal void RemoveData<T>() where T : unmanaged => Ecs.RemoveData<T>(this);

    public bool Equals(EntityRef other) => Inner.Bits == other.Inner.Bits;
    public override bool Equals(object? obj) => obj is EntityRef h && Equals(h);
    public override int GetHashCode() => Inner.Bits.GetHashCode();
    public static bool operator ==(EntityRef a, EntityRef b) => a.Equals(b);
    public static bool operator !=(EntityRef a, EntityRef b) => !a.Equals(b);
    public override string ToString() => $"Entity({Inner.Bits >> 32}:{Inner.Bits & 0xFFFFFFFF})";
}
