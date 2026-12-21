namespace Acacia.Engine.UI;

public readonly record struct UILengthPercentage(float Value, UILengthPercentageUnit Unit)
{
    public static UILengthPercentage Pixels(float value) => new(value, UILengthPercentageUnit.Px);

    public static UILengthPercentage Percent(float value) => new(value, UILengthPercentageUnit.Percent);
}
