#nullable enable

namespace Acacia.Engine.Tilemap;

/// <summary>An auto-tile call of a tilemap failed and changed no cell.</summary>
public sealed class AutoTileException : InvalidOperationException
{
    /// <summary>Why the call failed.</summary>
    public AutoTileError Error { get; }

    internal AutoTileException(AutoTileError error, string message)
        : base(message) => Error = error;
}
