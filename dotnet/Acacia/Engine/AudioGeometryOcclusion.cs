namespace Acacia.Engine;

public enum AudioGeometryDimension : byte
{
    TwoD = 2,
    ThreeD = 3,
}

public enum AudioGeometryOcclusionStatus : byte
{
    Pending,
    Ready,
    WorldUnavailable,
    NoPosition,
}

public readonly record struct AudioGeometryOcclusion
{
    public AudioGeometryDimension Dimension { get; init; } = AudioGeometryDimension.ThreeD;
    public uint LayerMask { get; init; } = uint.MaxValue;
    public bool IncludeTriggers { get; init; }
    public AudioOcclusion Blocked { get; init; } = new() { Occlusion = 1 };
    public float QueryIntervalSeconds { get; init; } = 0.1f;

    public AudioGeometryOcclusion() { }

    internal FfiAudioGeometryOcclusionOptions ToNative()
    {
        if (Dimension is not (AudioGeometryDimension.TwoD or AudioGeometryDimension.ThreeD))
            throw new ArgumentOutOfRangeException(nameof(Dimension));
        Blocked.Validate();
        if (!float.IsFinite(QueryIntervalSeconds) || QueryIntervalSeconds < 0 || QueryIntervalSeconds > 60)
            throw new ArgumentOutOfRangeException(nameof(QueryIntervalSeconds));
        return new FfiAudioGeometryOcclusionOptions
        {
            Dimension = (byte)Dimension,
            LayerMask = LayerMask,
            IncludeTriggers = IncludeTriggers ? (byte)1 : (byte)0,
            Occlusion = Blocked.Occlusion,
            Obstruction = Blocked.Obstruction,
            QueryIntervalSeconds = QueryIntervalSeconds,
        };
    }

    internal static AudioGeometryOcclusion FromNative(FfiAudioGeometryOcclusionOptions value) => new()
    {
        Dimension = (AudioGeometryDimension)value.Dimension,
        LayerMask = value.LayerMask,
        IncludeTriggers = value.IncludeTriggers != 0,
        Blocked = new AudioOcclusion { Occlusion = value.Occlusion, Obstruction = value.Obstruction },
        QueryIntervalSeconds = value.QueryIntervalSeconds,
    };
}

public readonly record struct AudioGeometryOcclusionState(
    AudioGeometryOcclusion Options,
    AudioGeometryOcclusionStatus Status,
    byte CheckedListeners,
    byte BlockedListeners);
