using System.Numerics;

namespace Acacia.Engine.Mathematics;

/// <summary>
/// The members <see cref="Plane"/> lacks next to its Rust twin <c>acacia_core::Plane</c>, under the same
/// names. Both keep the <c>Normal · p + D = 0</c> convention, so <c>D</c> means the same in either language.
/// </summary>
[NoRustTwin("Extends System.Numerics.Plane; the Rust twins are acacia_core::Plane's own members.")]
public static class PlaneExtensions
{
    extension(Plane)
    {
        /// <summary>The plane through <paramref name="point"/> with normal <paramref name="normal"/>.</summary>
        public static Plane FromNormalAndPoint(Vector3 normal, Vector3 point)
        {
            RuntimeReferenceGuards.RequireFinite(normal, nameof(normal));
            RuntimeReferenceGuards.RequireFinite(point, nameof(point));
            return new Plane(normal, -Vector3.Dot(normal, point));
        }
    }

    extension(Plane plane)
    {
        /// <summary>
        /// Signed distance from <paramref name="point"/> to the plane, <c>Normal · p + D</c>: a true distance when
        /// the normal has unit length, positive on the side the normal points into.
        /// </summary>
        public float SignedDistance(Vector3 point)
        {
            RuntimeReferenceGuards.RequireFinite(point, nameof(point));
            return Plane.DotCoordinate(plane, point);
        }
    }
}
