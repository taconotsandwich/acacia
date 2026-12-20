#nullable enable

namespace Acacia.Engine.Rendering;

/// <summary>
/// A typed render target addressed by a script feature's declared passes.
/// Built-in properties name the camera's standard targets; <see cref="Named"/>
/// addresses package-provided or transient graph targets by name.
/// </summary>
public readonly struct AcaciaRenderTarget : IEquatable<AcaciaRenderTarget>
{
    internal const byte TagCameraColor = 0;
    internal const byte TagCameraDepth = 1;
    internal const byte TagCameraLdr = 2;
    internal const byte TagFrameOutput = 3;
    internal const byte TagNamed = 4;

    private readonly byte _tag;
    private readonly string? _namedTarget;

    private AcaciaRenderTarget(byte tag, string? namedTarget)
    {
        _tag = tag;
        _namedTarget = namedTarget;
    }

    public static AcaciaRenderTarget CameraColor { get; } = new(TagCameraColor, null);
    public static AcaciaRenderTarget CameraDepth { get; } = new(TagCameraDepth, null);
    public static AcaciaRenderTarget CameraLdr { get; } = new(TagCameraLdr, null);
    public static AcaciaRenderTarget FrameOutput { get; } = new(TagFrameOutput, null);

    public static AcaciaRenderTarget Named(string name)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(name);
        return new AcaciaRenderTarget(TagNamed, name);
    }

    internal byte Tag => _tag;

    public string Name =>
        _tag switch
        {
            TagCameraColor => "camera_color",
            TagCameraDepth => "camera_depth",
            TagCameraLdr => "camera_ldr",
            TagFrameOutput => "frame_output",
            TagNamed => _namedTarget ?? string.Empty,
            _ => string.Empty,
        };

    public bool IsBuiltIn => _tag != TagNamed;

    public bool Equals(AcaciaRenderTarget other) =>
        _tag == other._tag && string.Equals(_namedTarget, other._namedTarget, StringComparison.Ordinal);

    public override bool Equals(object? obj) => obj is AcaciaRenderTarget other && Equals(other);

    public override int GetHashCode() => HashCode.Combine(_tag, _namedTarget ?? string.Empty);

    public override string ToString() => Name;

    public static bool operator ==(AcaciaRenderTarget left, AcaciaRenderTarget right) => left.Equals(right);

    public static bool operator !=(AcaciaRenderTarget left, AcaciaRenderTarget right) => !left.Equals(right);
}
