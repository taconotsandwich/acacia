namespace Acacia.Engine.Audio;

public readonly record struct AudioOcclusion
{
    public float Occlusion { get; init; }
    public float Obstruction { get; init; }

    internal void Validate() =>
        AudioGuards.RequireParameter(
            Occlusion is >= 0f and <= 1f && Obstruction is >= 0f and <= 1f,
            "occlusion",
            "occlusion and obstruction must be finite and in 0..=1"
        );
}
