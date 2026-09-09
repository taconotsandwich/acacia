namespace Acacia.Engine;

public readonly record struct AudioSpatializer(string Name)
{
    public static AudioSpatializer Panning => new("panning");
    public static AudioSpatializer Hrtf => new("hrtf");
}
