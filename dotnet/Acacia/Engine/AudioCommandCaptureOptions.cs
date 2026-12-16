namespace Acacia.Engine;

internal sealed record AudioCommandCaptureOptions
{
    public uint MaxCheckpointBytes { get; init; } = 16 * 1024 * 1024;
    public uint MaxInputBytes { get; init; } = 16 * 1024 * 1024;
    public uint MaxCommands { get; init; } = 4096;
    public uint MaxPayloadBytes { get; init; } = 16 * 1024 * 1024;
    public uint MaxRenderBlocks { get; init; } = 65536;

    internal FfiAudioCommandCaptureOptions ToNative() =>
        new()
        {
            MaxCheckpointBytes = MaxCheckpointBytes,
            MaxInputBytes = MaxInputBytes,
            MaxCommands = MaxCommands,
            MaxPayloadBytes = MaxPayloadBytes,
            MaxRenderBlocks = MaxRenderBlocks,
        };
}
