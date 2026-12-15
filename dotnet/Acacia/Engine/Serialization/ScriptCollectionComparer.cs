namespace Acacia.Engine.Serialization;

internal static class ScriptCollectionComparer
{
    internal static IEqualityComparer<T> Default<T>() => EqualityComparer<T>.Default;

    internal static void RequireSupported<T>(IEqualityComparer<T> comparer, string parameterName)
    {
        if (ReferenceEquals(comparer, EqualityComparer<T>.Default))
            return;
        if (comparer is IScriptCollectionWireComparer)
            return;
        if (typeof(T) == typeof(string) && ReferenceEquals(comparer, StringComparer.Ordinal))
            return;

        throw new NotSupportedException(
            $"{parameterName} uses a custom comparer. Woven collections support only the default comparer or "
                + "StringComparer.Ordinal."
        );
    }

    internal static void ValidateCopyTo<T>(T[]? array, int index, int count)
    {
        if (array == null)
            throw new ArgumentNullException(nameof(array));
        if (index < 0)
            throw new ArgumentOutOfRangeException(nameof(index));
        if (array.Length - index < count)
            throw new ArgumentException("Destination array is not long enough.", nameof(array));
    }

    internal static void ValidateNonGenericCopyTo(Array? array, int index, int count)
    {
        if (array == null)
            throw new ArgumentNullException(nameof(array));
        if (array.Rank != 1)
            throw new ArgumentException("Only single-dimensional arrays are supported.", nameof(array));
        if (array.GetLowerBound(0) != 0)
            throw new ArgumentException("Non-zero lower-bound arrays are not supported.", nameof(array));
        if (index < 0)
            throw new ArgumentOutOfRangeException(nameof(index));
        if (array.Length - index < count)
            throw new ArgumentException("Destination array is not long enough.", nameof(array));
    }
}
