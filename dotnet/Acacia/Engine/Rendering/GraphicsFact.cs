#nullable enable

namespace Acacia.Engine.Rendering;

public readonly record struct GraphicsFact<T>
{
    private readonly T _value;

    internal GraphicsFact(GraphicsFactQuality quality, T value)
    {
        Quality = quality;
        _value = value;
    }

    public GraphicsFactQuality Quality { get; }
    public bool IsAvailable => Quality != GraphicsFactQuality.Unavailable;
    public T Value => IsAvailable
        ? _value
        : throw new InvalidOperationException("This graphics fact is unavailable.");
}
