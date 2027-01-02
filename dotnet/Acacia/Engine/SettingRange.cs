namespace Acacia.Engine;

public readonly record struct SettingRange
{
    public double? Min { get; }
    public double? Max { get; }

    public SettingRange(double? min, double? max)
    {
        if (min is double a && !double.IsFinite(a) || max is double b && !double.IsFinite(b) || min > max)
            throw new SettingException(SettingErrorCode.InvalidSchema, "Invalid inclusive field range.");
        Min = min;
        Max = max;
    }
}
