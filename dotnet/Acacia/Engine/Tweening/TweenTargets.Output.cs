namespace Acacia.Engine.Tweening;

public static partial class TweenTargets
{
    /// <summary>Create a native value destination with a deferred typed setter.</summary>
    /// <remarks>
    /// The initial value seeds retained native storage. Later plays capture its
    /// latest sampled value. Writes coalesce until DrainCallbacks, including
    /// seeking and preview, and run before marker and termination callbacks.
    /// Reset discards undelivered runtime samples and delivers preview restoration.
    /// </remarks>
    public static TweenTarget<T> Output<T>(T initialValue, Action<T> output)
        where T : unmanaged
    {
        ArgumentNullException.ThrowIfNull(output);
        return new(new(default, Output: TweenOutputBinding.Create(initialValue, output)));
    }
}
