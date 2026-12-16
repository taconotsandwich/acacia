namespace Acacia.Engine.Zones;

public readonly record struct ZoneRange
{
    public double? Min { get; }
    public double? Max { get; }

    public ZoneRange(double? min, double? max)
    {
        if (min is double a && !double.IsFinite(a) || max is double b && !double.IsFinite(b) || min > max)
            throw new ZoneError(ZoneErrorCode.InvalidSchema, "Invalid inclusive field range.");
        Min = min;
        Max = max;
    }
}
