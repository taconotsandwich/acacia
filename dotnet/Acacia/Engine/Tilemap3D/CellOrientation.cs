using System.Numerics;
using Acacia.Engine.Mathematics;

namespace Acacia.Engine.Tilemap3D;

/// <summary>One of the 24 axis-aligned rotations a <see cref="Tilemap3D"/> cell can take.</summary>
/// <remarks>
/// <para>
/// The index is <c>up * 4 + quarterTurns</c>: the cell first turns
/// <see cref="QuarterTurns"/> times right-handed about +Y, then a tilt takes
/// +Y to <see cref="Up"/>. The tilts are the identity, 180 degrees about X,
/// -90 about Z, +90 about Z, +90 about X and -90 about X, in
/// <see cref="CellAxis"/> order. <c>default</c> is the identity.
/// </para>
/// <para>
/// The Rust <c>CellOrientation</c> uses the same table, pinned by
/// <c>crates/acacia-tilemap3d/src/tests/fixtures/cell_orientations.txt</c>, so
/// an index means the same rotation on both sides of the boundary.
/// </para>
/// </remarks>
public readonly struct CellOrientation : IEquatable<CellOrientation>
{
    /// <summary>The number of orientations.</summary>
    public static int Count => 24;

    // Column-vector rotation matrix rows by index: Rotations[i * 9 + r * 3 + c].
    private static readonly sbyte[] Rotations =
    [
        1,
        0,
        0,
        0,
        1,
        0,
        0,
        0,
        1,
        0,
        0,
        1,
        0,
        1,
        0,
        -1,
        0,
        0,
        -1,
        0,
        0,
        0,
        1,
        0,
        0,
        0,
        -1,
        0,
        0,
        -1,
        0,
        1,
        0,
        1,
        0,
        0,
        1,
        0,
        0,
        0,
        -1,
        0,
        0,
        0,
        -1,
        0,
        0,
        1,
        0,
        -1,
        0,
        1,
        0,
        0,
        -1,
        0,
        0,
        0,
        -1,
        0,
        0,
        0,
        1,
        0,
        0,
        -1,
        0,
        -1,
        0,
        -1,
        0,
        0,
        0,
        1,
        0,
        -1,
        0,
        0,
        0,
        0,
        1,
        0,
        1,
        0,
        0,
        0,
        -1,
        -1,
        0,
        0,
        0,
        1,
        0,
        1,
        0,
        0,
        0,
        0,
        -1,
        0,
        1,
        0,
        0,
        0,
        1,
        1,
        0,
        0,
        0,
        -1,
        0,
        1,
        0,
        0,
        0,
        0,
        1,
        0,
        -1,
        0,
        0,
        0,
        1,
        -1,
        0,
        0,
        0,
        -1,
        0,
        -1,
        0,
        0,
        0,
        0,
        -1,
        0,
        -1,
        0,
        0,
        0,
        -1,
        1,
        0,
        0,
        1,
        0,
        0,
        0,
        0,
        -1,
        0,
        1,
        0,
        0,
        0,
        1,
        1,
        0,
        0,
        0,
        1,
        0,
        -1,
        0,
        0,
        0,
        0,
        1,
        0,
        1,
        0,
        0,
        0,
        -1,
        -1,
        0,
        0,
        0,
        1,
        0,
        1,
        0,
        0,
        0,
        0,
        1,
        0,
        -1,
        0,
        0,
        0,
        1,
        -1,
        0,
        0,
        0,
        -1,
        0,
        -1,
        0,
        0,
        0,
        0,
        -1,
        0,
        -1,
        0,
        0,
        0,
        -1,
        1,
        0,
        0,
        0,
        -1,
        0,
    ];

    // Right-handed quarter turns about the world axes.
    private static readonly CellOrientation XTurn = new(16);
    private static readonly CellOrientation YTurn = new(1);
    private static readonly CellOrientation ZTurn = new(12);

    private readonly byte _index;

    /// <summary>The orientation at <paramref name="index"/>.</summary>
    /// <exception cref="ArgumentOutOfRangeException"><paramref name="index"/> is not in 0 to 23.</exception>
    public CellOrientation(int index)
    {
        if ((uint)index >= (uint)Count)
            throw new ArgumentOutOfRangeException(nameof(index), index, "Orientation index must be 0 to 23.");
        _index = (byte)index;
    }

    /// <summary>The orientation that turns <paramref name="quarterTurns"/> times
    /// about +Y and then takes +Y to <paramref name="up"/>.</summary>
    /// <exception cref="ArgumentOutOfRangeException">
    /// <paramref name="up"/> is not a <see cref="CellAxis"/>, or
    /// <paramref name="quarterTurns"/> is not in 0 to 3.
    /// </exception>
    public CellOrientation(CellAxis up, int quarterTurns)
    {
        if ((uint)up > (uint)CellAxis.NegativeZ)
            throw new ArgumentOutOfRangeException(nameof(up), up, "Not a cell axis.");
        if ((uint)quarterTurns > 3)
            throw new ArgumentOutOfRangeException(nameof(quarterTurns), quarterTurns, "Quarter turns must be 0 to 3.");
        _index = (byte)((int)up * 4 + quarterTurns);
    }

    /// <summary>No rotation, index 0.</summary>
    public static CellOrientation Identity => default;

    /// <summary>The index, 0 to 23.</summary>
    public int Index => _index;

    /// <summary>The axis the cell's +Y turns to.</summary>
    public CellAxis Up => (CellAxis)(_index / 4);

    /// <summary>The quarter turns about +Y applied before the tilt, 0 to 3.</summary>
    public int QuarterTurns => _index % 4;

    /// <summary>The rotation as a <see cref="Matrix4x4"/>, for
    /// <see cref="Vector3.Transform(Vector3, Matrix4x4)"/>.</summary>
    public Matrix4x4 ToMatrix()
    {
        // System.Numerics transforms row vectors (v * M), so M is the
        // transpose of the column-vector rows.
        return new Matrix4x4(
            At(0, 0),
            At(1, 0),
            At(2, 0),
            0f,
            At(0, 1),
            At(1, 1),
            At(2, 1),
            0f,
            At(0, 2),
            At(1, 2),
            At(2, 2),
            0f,
            0f,
            0f,
            0f,
            1f
        );
    }

    /// <summary>The rotation as a unit quaternion.</summary>
    public Quaternion ToQuaternion() => Quaternion.CreateFromRotationMatrix(ToMatrix());

    /// <summary>Rotates a cell offset, as for a rotated paste.</summary>
    /// <remarks>Each component of the result is a component of
    /// <paramref name="offset"/> or its negation, wrapping at <see cref="int.MinValue"/>.</remarks>
    public Vector3Int Rotate(Vector3Int offset) => new(Row(0, offset), Row(1, offset), Row(2, offset));

    /// <summary>The orientation that undoes this one.</summary>
    public CellOrientation Inverse()
    {
        Span<int> transposed = stackalloc int[9];
        for (int r = 0; r < 3; r++)
        for (int c = 0; c < 3; c++)
            transposed[r * 3 + c] = At(c, r);
        return FromRows(transposed);
    }

    /// <summary>The orientation nearest to <paramref name="rotation"/>.</summary>
    /// <remarks>
    /// Nearest is the largest <c>trace(Rᵀ M)</c>, where <c>M</c> is the
    /// rotation's matrix. Ties, and a rotation with a non-finite component,
    /// go to the lowest index.
    /// </remarks>
    public static CellOrientation FromRotation(Quaternion rotation)
    {
        Matrix4x4 m = Matrix4x4.CreateFromQuaternion(rotation);
        // Column-vector entries: at[r, c] is M(c + 1, r + 1).
        ReadOnlySpan<float> at = [m.M11, m.M21, m.M31, m.M12, m.M22, m.M32, m.M13, m.M23, m.M33];
        int best = 0;
        float bestTrace = float.NegativeInfinity;
        for (int index = 0; index < Count; index++)
        {
            float trace = 0f;
            for (int k = 0; k < 9; k++)
                trace += Rotations[index * 9 + k] * at[k];
            if (trace > bestTrace)
            {
                best = index;
                bestTrace = trace;
            }
        }
        return new CellOrientation(best);
    }

    /// <summary>This orientation turned <paramref name="quarterTurns"/> times
    /// right-handed about the world X axis; negative turns go the other way.</summary>
    public CellOrientation RotateX(int quarterTurns = 1) => Pow(XTurn, quarterTurns) * this;

    /// <summary>This orientation turned about the world Y axis.</summary>
    public CellOrientation RotateY(int quarterTurns = 1) => Pow(YTurn, quarterTurns) * this;

    /// <summary>This orientation turned about the world Z axis.</summary>
    public CellOrientation RotateZ(int quarterTurns = 1) => Pow(ZTurn, quarterTurns) * this;

    /// <summary><c>a * b</c> applies <paramref name="b"/> first, then
    /// <paramref name="a"/>, like the matrix product.</summary>
    public static CellOrientation operator *(CellOrientation a, CellOrientation b)
    {
        Span<int> product = stackalloc int[9];
        for (int r = 0; r < 3; r++)
        for (int c = 0; c < 3; c++)
            product[r * 3 + c] = a.At(r, 0) * b.At(0, c) + a.At(r, 1) * b.At(1, c) + a.At(r, 2) * b.At(2, c);
        return FromRows(product);
    }

    private static CellOrientation Pow(CellOrientation turn, int quarterTurns)
    {
        CellOrientation turned = Identity;
        int count = ((quarterTurns % 4) + 4) % 4;
        for (int i = 0; i < count; i++)
            turned = turn * turned;
        return turned;
    }

    private static CellOrientation FromRows(ReadOnlySpan<int> rows)
    {
        for (int index = 0; index < Count; index++)
        {
            bool same = true;
            for (int k = 0; k < 9 && same; k++)
                same = Rotations[index * 9 + k] == rows[k];
            if (same)
                return new CellOrientation(index);
        }
        throw new InvalidOperationException("The cell orientations are closed under composition and inverse.");
    }

    private int At(int row, int column) => Rotations[_index * 9 + row * 3 + column];

    private int Row(int row, Vector3Int v) => unchecked(At(row, 0) * v.X + At(row, 1) * v.Y + At(row, 2) * v.Z);

    public bool Equals(CellOrientation other) => _index == other._index;

    public override bool Equals(object? obj) => obj is CellOrientation o && Equals(o);

    public override int GetHashCode() => _index;

    public static bool operator ==(CellOrientation a, CellOrientation b) => a.Equals(b);

    public static bool operator !=(CellOrientation a, CellOrientation b) => !a.Equals(b);

    public override string ToString() => $"CellOrientation({Index}: up {Up}, {QuarterTurns} turns)";
}
