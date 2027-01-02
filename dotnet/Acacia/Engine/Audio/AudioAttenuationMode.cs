namespace Acacia.Engine.Audio;

/// <summary>How a sound's gain falls between its minimum and maximum distance.</summary>
public abstract record AudioAttenuationMode
{
    private AudioAttenuationMode() { }

    /// <summary>The gain falls evenly with distance.</summary>
    public sealed record Linear : AudioAttenuationMode;

    /// <summary>The gain is the minimum distance over the distance.</summary>
    public sealed record Inverse : AudioAttenuationMode;

    /// <summary>The square of <see cref="Inverse"/>, as sound spreads in the open.</summary>
    public sealed record InverseSquared : AudioAttenuationMode;

    /// <summary>The gain falls evenly with the logarithm of distance.</summary>
    public sealed record Logarithmic : AudioAttenuationMode;

    /// <summary>
    /// The gain follows <paramref name="Curve"/>, at most 4096 points in rising distance, linearly interpolated.
    /// </summary>
    public sealed record Custom(IReadOnlyList<AudioAttenuationPoint> Curve) : AudioAttenuationMode
    {
        /// <summary>Whether both follow the same points.</summary>
        public bool Equals(Custom? other) => other is not null && Curve.SequenceEqual(other.Curve);

        /// <inheritdoc/>
        public override int GetHashCode()
        {
            var hash = new HashCode();
            foreach (AudioAttenuationPoint point in Curve)
                hash.Add(point);
            return hash.ToHashCode();
        }
    }

    internal static AudioAttenuationMode Default { get; } = new InverseSquared();

    internal byte Code =>
        this switch
        {
            Linear => 0,
            Inverse => 1,
            InverseSquared => 2,
            Logarithmic => 3,
            _ => CustomCode,
        };

    internal const byte CustomCode = 4;

    /// <summary>
    /// The model native code names by <paramref name="code"/>; a custom one follows <paramref name="curve"/>.
    /// </summary>
    internal static AudioAttenuationMode FromNative(byte code, IReadOnlyList<AudioAttenuationPoint> curve) =>
        code switch
        {
            0 => new Linear(),
            1 => new Inverse(),
            2 => Default,
            3 => new Logarithmic(),
            CustomCode => new Custom(curve),
            _ => throw new InvalidOperationException("Unknown audio attenuation model."),
        };
}
