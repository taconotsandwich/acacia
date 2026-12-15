namespace Acacia.Engine.Tweening;

internal static class TweenErrors
{
    internal static TweenException Create(TweenError error, params object?[] details) =>
        new(error, string.Join(" ", details));

    internal static void RequireName(string? value)
    {
        if (string.IsNullOrWhiteSpace(value))
            throw new TweenException(TweenError.MissingBinding, "A binding name is required.");
    }

    internal static void RequireEnum<T>(T value, string name)
        where T : struct, Enum
    {
        try
        {
            EnumGuards.ThrowIfUndefined(value, name);
        }
        catch (ArgumentOutOfRangeException error)
        {
            throw new TweenException(TweenError.InvalidValue, error.Message);
        }
    }
}
