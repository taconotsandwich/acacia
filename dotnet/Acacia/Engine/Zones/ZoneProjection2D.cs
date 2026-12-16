#nullable enable

using System.Numerics;

namespace Acacia.Engine.Zones;

internal readonly record struct ZoneProjection2D(Vector2 Point, bool Inside, float Distance);
