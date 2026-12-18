namespace Acacia.Engine.Audio;

public readonly record struct AudioOcclusion
{
    public float Occlusion { get; init; }
    public float Obstruction { get; init; }

    internal void Validate()
    {
        AudioGuards.RequireMasterVolume(Occlusion, nameof(Occlusion));
        AudioGuards.RequireMasterVolume(Obstruction, nameof(Obstruction));
    }
}
