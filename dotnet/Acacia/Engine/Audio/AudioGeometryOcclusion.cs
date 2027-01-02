using Acacia.Engine.Physics;

namespace Acacia.Engine.Audio;

/// <summary>How walls between a voice and its listeners muffle it, found by casting rays.</summary>
public readonly record struct AudioGeometryOcclusion
{
    private static readonly AudioOcclusion DefaultBlocked = new() { Occlusion = 1 };

    private readonly PhysicsLayerMask? _layerMask;
    private readonly AudioOcclusion? _blocked;
    private readonly float? _queryIntervalSeconds;

    /// <summary>The physics world the rays are cast in. Defaults to 3D.</summary>
    public AudioGeometryDimension Dimension { get; init; }

    /// <summary>The layers that block sound. Defaults to every layer.</summary>
    public PhysicsLayerMask LayerMask
    {
        get => _layerMask ?? PhysicsLayerMask.All;
        init => _layerMask = Unset.Store(value, PhysicsLayerMask.All);
    }

    public bool IncludeTriggers { get; init; }

    /// <summary>What a blocked path costs. Defaults to full occlusion.</summary>
    public AudioOcclusion Blocked
    {
        get => _blocked ?? DefaultBlocked;
        init => _blocked = Unset.Store(value, DefaultBlocked);
    }

    /// <summary>
    /// Minimum game-time interval between ray queries. Zero queries every update. Defaults to a tenth of a second.
    /// </summary>
    public float QueryIntervalSeconds
    {
        get => _queryIntervalSeconds ?? 0.1f;
        init => _queryIntervalSeconds = Unset.Store(value, 0.1f);
    }

    /// <summary>
    /// Off, any hit applies <see cref="Blocked"/> once. On, the transmission of every surface the ray crosses
    /// accumulates, and a collider without a usable <c>AudioSurface</c> material costs <see cref="Blocked"/>.
    /// </summary>
    public bool SurfaceMaterials { get; init; }

    internal FfiAudioGeometryOcclusionOptions ToNative()
    {
        EnumGuards.ThrowIfUndefined(Dimension, nameof(Dimension));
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
