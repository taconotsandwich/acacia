#nullable enable

using System.Numerics;

namespace Acacia.Engine.Zones;

internal readonly record struct ZoneProjection3D(Vector3 Point, bool Inside, float Distance);
