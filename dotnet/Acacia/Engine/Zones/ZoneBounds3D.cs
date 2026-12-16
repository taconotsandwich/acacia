#nullable enable

using System.Numerics;

namespace Acacia.Engine.Zones;

internal readonly record struct ZoneBounds3D(Vector3 Min, Vector3 Max);
