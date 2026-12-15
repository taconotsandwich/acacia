namespace Acacia.Engine.UI;

public readonly record struct UIPosition2(UILengthPercentage X, UILengthPercentage Y)
{
    public static UIPosition2 Pixels(float x, float y) =>
        new(UILengthPercentage.Pixels(x), UILengthPercentage.Pixels(y));

    internal void WriteTo(Span<byte> bytes)
    {
        X.WriteTo(bytes);
        Y.WriteTo(bytes[8..]);
    }
}
