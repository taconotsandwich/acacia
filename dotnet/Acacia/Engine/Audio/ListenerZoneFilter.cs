using Acacia.Engine.Zones;

namespace Acacia.Engine.Audio;

/// <summary>The zones a listener slot hears: those of one dimension on one of the layers.</summary>
public readonly record struct ListenerZoneFilter(AudioGeometryDimension Dimension, ZoneLayerMask Layers);
