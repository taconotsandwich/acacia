namespace Acacia.Engine.Audio;

/// <summary>A playing audio event instance. Only the engine gives one out; zero is no instance.</summary>
public readonly record struct AudioEventId
{
    internal AudioEventId(uint value) => Value = value;

    public uint Value { get; }
}
