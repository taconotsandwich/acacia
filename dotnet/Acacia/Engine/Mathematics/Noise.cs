using System.Numerics;

namespace Acacia.Engine.Mathematics;

/// <summary>
/// Deterministic CPU value noise: an integer-hash lattice of values in [-1, 1), blended with
/// Perlin's quintic fade, and fractional Brownian motion (summed octaves) over it.
/// </summary>
/// <remarks>
/// Every method is a pure function of its point and seed, gives the same bits on every platform
/// and in Rust (<c>acacia_core::Noise</c>), and stays in [-1, 1) for finite input.
/// </remarks>
public static class Noise
{
    private const int MinOctaves = 1;
    private const int MaxOctaves = 8;

    /// <summary>One octave of 2D value noise at <paramref name="point"/>, in [-1, 1).</summary>
    public static float Value2D(Vector2 point, uint seed)
    {
        float floorX = MathF.Floor(point.X);
        float floorY = MathF.Floor(point.Y);
        int ix = (int)floorX;
        int iy = (int)floorY;
        float u = Fade(point.X - floorX);
        float v = Fade(point.Y - floorY);
        float c00 = Lattice2D(ix, iy, seed);
        float c10 = Lattice2D(ix + 1, iy, seed);
        float c01 = Lattice2D(ix, iy + 1, seed);
        float c11 = Lattice2D(ix + 1, iy + 1, seed);
        return Lerp(Lerp(c00, c10, u), Lerp(c01, c11, u), v);
    }

    /// <summary>One octave of 3D value noise at <paramref name="point"/>, in [-1, 1).</summary>
    public static float Value3D(Vector3 point, uint seed)
    {
        float floorX = MathF.Floor(point.X);
        float floorY = MathF.Floor(point.Y);
        float floorZ = MathF.Floor(point.Z);
        int ix = (int)floorX;
        int iy = (int)floorY;
        int iz = (int)floorZ;
        int jx = ix + 1;
        int jy = iy + 1;
        int jz = iz + 1;
        float u = Fade(point.X - floorX);
        float v = Fade(point.Y - floorY);
        float w = Fade(point.Z - floorZ);
        float x00 = Lerp(Lattice3D(ix, iy, iz, seed), Lattice3D(jx, iy, iz, seed), u);
        float x10 = Lerp(Lattice3D(ix, jy, iz, seed), Lattice3D(jx, jy, iz, seed), u);
        float x01 = Lerp(Lattice3D(ix, iy, jz, seed), Lattice3D(jx, iy, jz, seed), u);
        float x11 = Lerp(Lattice3D(ix, jy, jz, seed), Lattice3D(jx, jy, jz, seed), u);
        return Lerp(Lerp(x00, x10, v), Lerp(x01, x11, v), w);
    }

    /// <summary>
    /// Fractional Brownian motion of 2D value noise: <paramref name="octaves"/> octaves, each at
    /// twice the frequency and half the amplitude of the last, normalized by the total amplitude
    /// so the sum stays in [-1, 1). <paramref name="octaves"/> is clamped to 1..8.
    /// </summary>
    public static float Fbm2D(Vector2 point, int octaves, uint seed)
    {
        int count = Math.Clamp(octaves, MinOctaves, MaxOctaves);
        float frequency = 1f;
        float amplitude = 1f;
        float sum = 0f;
        float total = 0f;
        for (int octave = 0; octave < count; octave++)
        {
            sum += Value2D(point * frequency, seed) * amplitude;
            total += amplitude;
            frequency *= 2f;
            amplitude *= 0.5f;
        }

        return sum / total;
    }

    /// <summary>Fractional Brownian motion of 3D value noise, as <see cref="Fbm2D"/>.</summary>
    public static float Fbm3D(Vector3 point, int octaves, uint seed)
    {
        int count = Math.Clamp(octaves, MinOctaves, MaxOctaves);
        float frequency = 1f;
        float amplitude = 1f;
        float sum = 0f;
        float total = 0f;
        for (int octave = 0; octave < count; octave++)
        {
            sum += Value3D(point * frequency, seed) * amplitude;
            total += amplitude;
            frequency *= 2f;
            amplitude *= 0.5f;
        }

        return sum / total;
    }

    // A 32-bit avalanche finalizer mapping a lattice key to well-mixed bits.
    private static uint Hash(uint x)
    {
        x ^= x >> 16;
        x *= 0x7feb_352d;
        x ^= x >> 15;
        x *= 0x846c_a68b;
        return x ^ (x >> 16);
    }

    // The top 24 bits of a hash, mapped to [-1, 1).
    private static float SignedUnit(uint bits) => (bits >> 8) * (1f / 16_777_216f) * 2f - 1f;

    private static float Lattice2D(int ix, int iy, uint seed) =>
        SignedUnit(Hash(((uint)ix * 0x8da6_b343) ^ ((uint)iy * 0xd816_3841) ^ seed));

    private static float Lattice3D(int ix, int iy, int iz, uint seed) =>
        SignedUnit(Hash(((uint)ix * 0x8da6_b343) ^ ((uint)iy * 0xd816_3841) ^ ((uint)iz * 0xcb1a_b31f) ^ seed));

    // Perlin's quintic fade 6t^5 - 15t^4 + 10t^3: zero first and second derivatives at the
    // lattice, so the field is C2 continuous.
    private static float Fade(float t) => t * t * t * (t * (t * 6f - 15f) + 10f);

    private static float Lerp(float a, float b, float t) => a + (b - a) * t;
}
