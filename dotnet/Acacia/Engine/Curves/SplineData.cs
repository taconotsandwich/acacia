#nullable enable
using System.Diagnostics.CodeAnalysis;

namespace Acacia.Engine.Curves;

/// <summary>
/// One value per point of a spline, kept beside it rather than inside its points, so a
/// component that follows a spline adds its own per-point data without changing the
/// spline. The value at index <c>i</c> belongs to the spline's point <c>i</c>.
/// </summary>
public sealed class SplineData<T>
{
    private readonly T[] _values;

    /// <summary>The data holding <paramref name="values"/>, the first for the spline's first point.</summary>
    public SplineData(IEnumerable<T> values)
    {
        ArgumentNullException.ThrowIfNull(values);
        _values = values.ToArray();
    }

    /// <summary>How many values the data holds.</summary>
    public int Count => _values.Length;

    /// <summary>Whether the data holds no value.</summary>
    public bool IsEmpty => _values.Length == 0;

    /// <summary>Every value, in point order.</summary>
    public IReadOnlyList<T> Values => Array.AsReadOnly(_values);

    /// <summary>The value of point <paramref name="index"/>; false past the values.</summary>
    public bool TryGet(int index, [MaybeNullWhen(false)] out T value)
    {
        if ((uint)index < (uint)_values.Length)
        {
            value = _values[index];
            return true;
        }
        value = default;
        return false;
    }
}
