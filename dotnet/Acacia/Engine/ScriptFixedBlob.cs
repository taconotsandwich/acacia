
namespace Acacia.Engine;

/// <summary>
/// Slot coordinates of one script's fixed-size fields inside the native arena.
/// Valid while the slot header generation still matches <see cref="Generation"/>.
/// A zero generation carries no blob.
/// </summary>
internal readonly record struct ScriptFixedBlob(
    ushort Page,
    ushort WordOffset,
    uint Length,
    uint Generation);
