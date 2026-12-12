namespace Acacia.Engine.Video;

internal static class VideoAbi
{
    internal const uint Version = 0;

    internal static void Validate(uint actual, string structure)
    {
        if (actual != Version)
            throw new InvalidOperationException(
                $"{structure} ABI: unsupported version {actual}; expected {Version}.");
    }
}
