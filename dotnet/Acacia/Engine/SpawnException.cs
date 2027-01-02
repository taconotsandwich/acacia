namespace Acacia.Engine;

/// <summary>A node was not spawned or created, and the world is unchanged.</summary>
public sealed class SpawnException : InvalidOperationException
{
    /// <summary>Why the call was refused.</summary>
    public SpawnError Error { get; }

    internal SpawnException(SpawnError error, string message)
        : base(message) => Error = error;

    /// <summary>What a spawn of an asset in <paramref name="state"/> failed with.</summary>
    internal static SpawnException ForAsset(AssetState state, string message) =>
        new(
            state switch
            {
                AssetState.Loaded => SpawnError.InvalidPlacement,
                AssetState.Failed or AssetState.Missing => SpawnError.InvalidAsset,
                _ => SpawnError.NotLoaded,
            },
            NativeErrors.Describe(message)
        );
}
