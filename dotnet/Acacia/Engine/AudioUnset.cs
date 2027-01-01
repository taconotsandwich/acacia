namespace Acacia.Engine;

/// <summary>
/// Backs a settings struct's field whose default is not zero. The field holds null for its default, so an unset
/// struct, a new one and one given the defaults by hand are equal.
/// </summary>
internal static class AudioUnset
{
    internal static T? Store<T>(T value, T fallback)
        where T : struct => EqualityComparer<T>.Default.Equals(value, fallback) ? null : value;
}
