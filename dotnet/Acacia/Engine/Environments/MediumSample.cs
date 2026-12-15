using System.Numerics;

namespace Acacia.Engine.Environments;

public readonly record struct MediumSample(Vector3 RayleighScattering, Vector3 MieScattering, Vector3 Extinction);
