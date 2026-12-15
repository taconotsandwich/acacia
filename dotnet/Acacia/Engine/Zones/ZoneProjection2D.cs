#nullable enable

using System.Numerics;

namespace Acacia.Engine.Zones;

public readonly record struct ZoneProjection2D(Vector2 Point, bool Inside, float Distance);
