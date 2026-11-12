namespace Acacia.Engine.Video;

internal static class VideoAbi
{
    internal const uint V1 = 1;

    internal static void Validate(uint actual, string structure)
    {
        if (actual != V1)
            throw new InvalidOperationException(
                $"{structure} ABI: unsupported version {actual}; expected {V1}.");
    }
}
