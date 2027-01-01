using System.Numerics;

namespace Acacia.Engine.Mathematics;

/// <summary>
/// A seeded pseudo-random generator: a SplitMix64 stream with ranges, unit circle and sphere
/// points and rotations drawn from it.
/// </summary>
/// <remarks>
/// The same seed gives the same sequence on every platform and in Rust (<c>acacia_core::SeededRandom</c>),
/// bit for bit, so networked prediction and replays can draw from it. Every float is built from
/// the top 24 bits of a draw, and the circle, sphere and rotation draws use rejection sampling
/// and a square root, never trigonometry, so both languages round alike. Not for cryptography.
/// </remarks>
public sealed class SeededRandom
{
    private const ulong Gamma = 0x9E37_79B9_7F4A_7C15;

    /// <summary>A generator whose sequence starts from <paramref name="seed"/>.</summary>
    public SeededRandom(ulong seed)
    {
        State = seed;
    }

    /// <summary>The generator's state; a generator set to it repeats the sequence from here.</summary>
    public ulong State { get; set; }

    /// <summary>The next 64 random bits.</summary>
    public ulong NextU64()
    {
        ulong value = SplitMix64Finalize(State + Gamma);
        State += Gamma;
        return value;
    }

    /// <summary>The next 32 random bits: the high half of <see cref="NextU64"/>.</summary>
    public uint NextU32() => (uint)(NextU64() >> 32);

    /// <summary>A float in [0, 1) with 24 random bits.</summary>
    public float Value() => (NextU32() >> 8) * (1f / 16_777_216f);

    /// <summary>A float in [min, max): <c>min + (max - min) * Value()</c>.</summary>
    public float Range(float min, float max) => min + (max - min) * Value();

    /// <summary>An integer in [min, max); <paramref name="min"/> when <c>max &lt;= min</c>.</summary>
    public int Range(int min, int max)
    {
        if (max <= min)
            return min;
        ulong span = (ulong)((long)max - min);
        ulong offset = ((ulong)NextU32() * span) >> 32;
        return (int)(min + (long)offset);
    }

    /// <summary>A point inside the unit circle, uniformly distributed.</summary>
    public Vector2 InsideUnitCircle()
    {
        while (true)
        {
            float x = SignedUnit();
            float y = SignedUnit();
            if (x * x + y * y <= 1f)
                return new Vector2(x, y);
        }
    }

    /// <summary>A point on the unit circle, uniformly distributed.</summary>
    public Vector2 OnUnitCircle()
    {
        while (true)
        {
            float x = SignedUnit();
            float y = SignedUnit();
            float lengthSquared = x * x + y * y;
            if (lengthSquared > 0f && lengthSquared <= 1f)
            {
                float length = MathF.Sqrt(lengthSquared);
                return new Vector2(x / length, y / length);
            }
        }
    }

    /// <summary>A point inside the unit sphere, uniformly distributed.</summary>
    public Vector3 InsideUnitSphere()
    {
        while (true)
        {
            float x = SignedUnit();
            float y = SignedUnit();
            float z = SignedUnit();
            if (x * x + y * y + z * z <= 1f)
                return new Vector3(x, y, z);
        }
    }

    /// <summary>A point on the unit sphere, uniformly distributed.</summary>
    public Vector3 OnUnitSphere()
    {
        while (true)
        {
            float x = SignedUnit();
            float y = SignedUnit();
            float z = SignedUnit();
            float lengthSquared = x * x + y * y + z * z;
            if (lengthSquared > 0f && lengthSquared <= 1f)
            {
                float length = MathF.Sqrt(lengthSquared);
                return new Vector3(x / length, y / length, z / length);
            }
        }
    }

    /// <summary>A unit rotation, uniformly distributed over all orientations.</summary>
    public Quaternion Rotation()
    {
        while (true)
        {
            float x = SignedUnit();
            float y = SignedUnit();
            float z = SignedUnit();
            float w = SignedUnit();
            float lengthSquared = x * x + y * y + z * z + w * w;
            if (lengthSquared > 0f && lengthSquared <= 1f)
            {
                float length = MathF.Sqrt(lengthSquared);
                return new Quaternion(x / length, y / length, z / length, w / length);
            }
        }
    }

    // A float in [-1, 1); exact, since Value() is a multiple of 2^-24.
    private float SignedUnit() => Range(-1f, 1f);

    private static ulong SplitMix64Finalize(ulong z)
    {
        z = (z ^ (z >> 30)) * 0xBF58_476D_1CE4_E5B9;
        z = (z ^ (z >> 27)) * 0x94D0_49BB_1331_11EB;
        return z ^ (z >> 31);
    }
}
