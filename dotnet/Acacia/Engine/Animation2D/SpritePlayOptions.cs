#nullable enable
using Acacia.Engine.Animation;

namespace Acacia.Engine.Animation2D;

/// <summary>Options for one tracked sprite animation playback.</summary>
public struct SpritePlayOptions
{
    private float? _speed;

    /// <summary>Playback speed multiplier, 1 unless set.</summary>
    public float Speed
    {
        get => _speed ?? 1f;
        set => _speed = value;
    }

    /// <summary>Optional owner that tracks and cancels this playback on exit.</summary>
    public PlaybackOwner Owner { get; set; }

    /// <summary>Policy when the animator is already playing.</summary>
    public SpriteReplacement Replacement { get; set; }

    public SpritePlayOptions(
        float speed,
        PlaybackOwner owner = default,
        SpriteReplacement replacement = SpriteReplacement.Interrupt
    )
    {
        Speed = speed;
        Owner = owner;
        Replacement = replacement;
    }
}
