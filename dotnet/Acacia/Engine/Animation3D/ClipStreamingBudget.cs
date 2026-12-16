#nullable enable
namespace Acacia.Engine.Animation3D;

internal readonly record struct ClipStreamingBudget(float LookaheadSeconds, uint MaxPrefetchSegments);
