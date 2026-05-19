namespace Acacia.Engine;

/// <summary>Thrown when an operation references an entity that has been destroyed or never existed.</summary>
public class InvalidEntityException : Exception
{
    /// <summary>The index of the entity that was accessed.</summary>
    public uint EntityId { get; }

    public InvalidEntityException(uint entityId)
        : base($"Entity {entityId} is not alive or does not exist.")
    {
        EntityId = entityId;
    }

    public InvalidEntityException(uint entityId, string message)
        : base(message)
    {
        EntityId = entityId;
    }
}
