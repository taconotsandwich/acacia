namespace Acacia.Engine;

/// <summary>One instance per voice or effect slot. Processing, reset, and frame queries
/// run on the audio thread: avoid allocation, blocking, and calls into engine APIs.
/// Disposal runs after native reclamation, outside the audio thread.</summary>
internal interface IAudioProcessor : IDisposable
{
    void Process(Span<float> interleaved, int frames);
    void Reset();
    ulong LatencyFrames { get; }
    ulong TailFrames { get; }
}
