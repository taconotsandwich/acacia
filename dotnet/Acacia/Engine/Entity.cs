namespace Acacia.Engine;

/// <summary>
/// A lightweight reference to an entity in the ECS world.
/// </summary>
[System.Runtime.InteropServices.StructLayout(System.Runtime.InteropServices.LayoutKind.Sequential)]
public readonly struct Entity : IEquatable<Entity>
{
    internal readonly ulong Bits;

    internal Entity(ulong bits) => Bits = bits;

    /// <summary>Check if this entity is still alive in the world.</summary>
    public bool IsAlive => EntityGuards.IsAlive(this);

    /// <summary>Read live/dead state for a batch of entity references.</summary>
    internal static unsafe void GetAliveStates(ReadOnlySpan<Entity> entities, Span<bool> alive)
    {
        int count = entities.Length;
        if (alive.Length < count)
            throw new ArgumentException(
                "Destination alive-state span is shorter than the entity batch.",
                nameof(alive)
            );
        if (count == 0)
            return;

        byte[] nativeValues = new byte[count];
        fixed (Entity* entityPtr = entities)
        fixed (byte* valuePtr = nativeValues)
        {
            StatusCode status = NativeMethods.acacia_entity_is_alive_batch(
                (IntPtr)entityPtr,
                (IntPtr)valuePtr,
                (UIntPtr)count
            );
            if (status != StatusCode.Ok)
                throw new InvalidOperationException(
                    NativeErrors.Describe("Entity alive-state batch read failed", status)
                );
        }

        for (int i = 0; i < count; i++)
            alive[i] = nativeValues[i] != 0;
    }

    /// <summary>
    /// Try to wrap this entity as a Node. Returns false if the entity is dead or is raw ECS-only data.
    /// </summary>
    public bool TryGetNode(out Node? node)
    {
        node = global::Acacia.Engine.Node.TryFromEntity(this);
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

    internal bool HasData<T>()
        where T : unmanaged => Ecs.HasData<T>(this);

    internal bool TryReadData<T>(out T value)
        where T : unmanaged => Ecs.TryReadData(this, out value);

    internal T ReadData<T>()
        where T : unmanaged => Ecs.ReadData<T>(this);

    internal void WriteData<T>(T value)
        where T : unmanaged => Ecs.WriteData(this, value);

    internal void RemoveData<T>()
        where T : unmanaged => Ecs.RemoveData<T>(this);

    public bool Equals(Entity other) => Bits == other.Bits;

    public override bool Equals(object? obj) => obj is Entity h && Equals(h);

    public override int GetHashCode() => Bits.GetHashCode();

    public static bool operator ==(Entity a, Entity b) => a.Equals(b);

    public static bool operator !=(Entity a, Entity b) => !a.Equals(b);

    public override string ToString() => $"Entity({Bits >> 32}:{Bits & 0xFFFFFFFF})";
}
