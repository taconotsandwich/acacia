namespace Acacia.Editor;

internal sealed record EditorHostRequest(
    string Api,
    IReadOnlyDictionary<string, object?> Arguments,
    Type? ExpectedResultType
)
{
    internal T RequiredArgument<T>(string name)
    {
        if (!Arguments.TryGetValue(name, out var value))
        {
            throw new ArgumentException($"Editor host route '{Api}' requires argument '{name}'.");
        }

        if (value is T typed)
        {
            return typed;
        }

        throw new ArgumentException(
            $"Editor host route '{Api}' expected argument '{name}' to be {typeof(T).FullName}."
        );
    }
}
