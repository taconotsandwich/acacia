namespace Acacia.Engine.Rendering3D;

/// <summary>
/// Every vertex's joint influences: one flat list, vertex after vertex, and a count per vertex,
/// up to 255, of the influences that are that vertex's. Each vertex's influences run strongest
/// first and their weights sum to 1. A vertex with no influence, or whose weights are all zero,
/// keeps them as they are: the mesh deformer leaves a renderer with such a vertex undeformed.
/// </summary>
public sealed class SkinInfluences
{
    private readonly byte[] _counts;
    private readonly SkinInfluence[] _influences;
    private readonly int[] _starts;

    /// <summary>
    /// Takes <c>counts[v]</c> of <paramref name="influences"/> for each vertex <c>v</c>, in order,
    /// sorts each vertex's strongest first, keeping the order of equal weights, and scales its
    /// weights to sum to 1.
    /// </summary>
    /// <exception cref="ArgumentException">The counts do not sum to the number of influences.</exception>
    /// <exception cref="ArgumentOutOfRangeException">
    /// A weight is negative or not finite, or a vertex's weights sum past <see cref="float.MaxValue"/>.
    /// </exception>
    public SkinInfluences(ReadOnlySpan<byte> counts, ReadOnlySpan<SkinInfluence> influences)
    {
        long counted = 0;
        foreach (byte count in counts)
            counted += count;
        if (counted != influences.Length)
            throw new ArgumentException(
                $"The vertex counts sum to {counted} influences but the list holds {influences.Length}.",
                nameof(counts)
            );

        _counts = counts.ToArray();
        _influences = influences.ToArray();
        _starts = new int[_counts.Length];
        int start = 0;
        for (int vertex = 0; vertex < _counts.Length; vertex++)
        {
            _starts[vertex] = start;
            Normalize(vertex, _influences.AsSpan(start, _counts[vertex]));
            MaxPerVertex = Math.Max(MaxPerVertex, _counts[vertex]);
            start += _counts[vertex];
        }
    }

    /// <summary>How many vertices the influences cover.</summary>
    public int VertexCount => _counts.Length;

    /// <summary>The most influences any one vertex has, or 0 without vertices.</summary>
    public byte MaxPerVertex { get; }

    internal ReadOnlySpan<byte> Counts => _counts;

    internal ReadOnlySpan<SkinInfluence> All => _influences;

    /// <summary>The influences of vertex <paramref name="index"/>, strongest first.</summary>
    /// <exception cref="ArgumentOutOfRangeException"><paramref name="index"/> names no vertex.</exception>
    public ReadOnlySpan<SkinInfluence> Vertex(int index)
    {
        if ((uint)index >= (uint)_counts.Length)
            throw new ArgumentOutOfRangeException(nameof(index), index, "The index names no vertex.");
        return _influences.AsSpan(_starts[index], _counts[index]);
    }

    private static void Normalize(int vertex, Span<SkinInfluence> influences)
    {
        for (int slot = 0; slot < influences.Length; slot++)
        {
            float weight = influences[slot].Weight;
            if (!float.IsFinite(weight))
                throw new ArgumentOutOfRangeException(
                    "influences",
                    weight,
                    $"Influence {slot} of vertex {vertex} has a weight that is not finite."
                );
            if (weight < 0)
                throw new ArgumentOutOfRangeException(
                    "influences",
                    weight,
                    $"Influence {slot} of vertex {vertex} has a negative weight."
                );
        }

        // A stable insertion sort, strongest first. The weights' bits order them as Rust's
        // total_cmp does: -0 below +0, then the positive weights.
        for (int next = 1; next < influences.Length; next++)
        {
            SkinInfluence moving = influences[next];
            int key = BitConverter.SingleToInt32Bits(moving.Weight);
            int slot = next - 1;
            while (slot >= 0 && BitConverter.SingleToInt32Bits(influences[slot].Weight) < key)
            {
                influences[slot + 1] = influences[slot];
                slot--;
            }
            influences[slot + 1] = moving;
        }

        float total = 0;
        for (int slot = 0; slot < influences.Length; slot++)
            total += influences[slot].Weight;
        if (!float.IsFinite(total))
            throw new ArgumentOutOfRangeException(
                "influences",
                total,
                $"The weights of vertex {vertex} sum past the largest finite value."
            );
        if (total > 0)
        {
            for (int slot = 0; slot < influences.Length; slot++)
                influences[slot].Weight /= total;
        }
    }
}
