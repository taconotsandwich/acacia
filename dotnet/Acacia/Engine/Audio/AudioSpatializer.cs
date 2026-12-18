namespace Acacia.Engine.Audio;

public readonly record struct AudioSpatializer(string Name)
{
    public static AudioSpatializer Panning => new("panning");
    public static AudioSpatializer Hrtf => new("hrtf");
}
