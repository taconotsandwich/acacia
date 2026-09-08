namespace Acacia.Engine.Video;

internal static class VideoAbi
{
    internal const uint V1 = 1;

    internal static void Validate(uint actual, string structure)
    {
        if (actual == V1)
            return;

        string mismatch = actual < V1
            ? $"predates first supported version {V1}; no pre-v1 ABI exists"
            : $"is newer than supported version {V1}";
        throw new InvalidOperationException(
            $"{structure} ABI version {actual} {mismatch}.");
    }
}
