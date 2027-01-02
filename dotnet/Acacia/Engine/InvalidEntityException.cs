namespace Acacia.Engine;

/// <summary>Thrown when an operation references an entity that has been destroyed or never existed.</summary>
public sealed class InvalidEntityException : InvalidOperationException
{
    /// <summary>The entity that was accessed.</summary>
    public Entity Entity { get; }

    internal InvalidEntityException(Entity entity)
        : this(entity, $"{entity} is not alive or does not exist.") { }

    internal InvalidEntityException(Entity entity, string message)
        : base(message) => Entity = entity;
}
