#nullable enable

using System.Numerics;

namespace Acacia.Engine.Zones;

public readonly record struct ZoneBounds3D(Vector3 Min, Vector3 Max);
