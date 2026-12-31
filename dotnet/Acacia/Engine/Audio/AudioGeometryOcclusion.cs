namespace Acacia.Engine.Audio;

public readonly record struct AudioGeometryOcclusion
{
    public AudioGeometryDimension Dimension { get; init; } = AudioGeometryDimension.ThreeD;
    public uint LayerMask { get; init; } = uint.MaxValue;
    public bool IncludeTriggers { get; init; }
    public AudioOcclusion Blocked { get; init; } = new() { Occlusion = 1 };

    /// <summary>Minimum game-time interval between ray queries. Zero queries every update.</summary>
    public float QueryIntervalSeconds { get; init; } = 0.1f;

    /// <summary>
    /// Off, any hit applies <see cref="Blocked"/> once. On, the transmission of every surface the ray crosses
    /// accumulates, and a collider without a usable <c>AudioSurface</c> material costs <see cref="Blocked"/>.
    /// </summary>
    public bool SurfaceMaterials { get; init; }

    public AudioGeometryOcclusion() { }

    internal FfiAudioGeometryOcclusionOptions ToNative()
    {
        if (Dimension is not (AudioGeometryDimension.TwoD or AudioGeometryDimension.ThreeD))
            throw new ArgumentOutOfRangeException(nameof(Dimension));
        Blocked.Validate();
        AudioGuards.RequireParameter(
            QueryIntervalSeconds is >= 0f and <= 60f,
            "geometry occlusion",
            "query interval must be finite and in 0..=60 seconds"
        );
        return new FfiAudioGeometryOcclusionOptions
        {
            Dimension = (byte)Dimension,
            LayerMask = LayerMask,
            IncludeTriggers = IncludeTriggers ? (byte)1 : (byte)0,
            SurfaceMaterials = SurfaceMaterials ? (byte)1 : (byte)0,
            Occlusion = Blocked.Occlusion,
            Obstruction = Blocked.Obstruction,
            QueryIntervalSeconds = QueryIntervalSeconds,
        };
    }

    internal static AudioGeometryOcclusion FromNative(FfiAudioGeometryOcclusionOptions value) =>
        new()
        {
            Dimension = (AudioGeometryDimension)value.Dimension,
            LayerMask = value.LayerMask,
            IncludeTriggers = value.IncludeTriggers != 0,
            SurfaceMaterials = value.SurfaceMaterials != 0,
            Blocked = new AudioOcclusion { Occlusion = value.Occlusion, Obstruction = value.Obstruction },
            QueryIntervalSeconds = value.QueryIntervalSeconds,
        };
}
