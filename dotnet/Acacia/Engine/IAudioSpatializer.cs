namespace Acacia.Engine;

internal interface IAudioSpatializer : IAudioProcessor
{
    /// <summary>Angles are in radians. Latency must remain constant across directions.</summary>
    void SetDirection(float azimuth, float elevation);
}
