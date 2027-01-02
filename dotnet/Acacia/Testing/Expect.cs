using System.Globalization;
using System.Runtime.CompilerServices;
using Acacia.Engine;
using Acacia.Engine.CompilerServices;

namespace Acacia.Testing;

public static class Expect
{
    public static void IsTrue(
        bool actual,
        string? message = null,
        [CallerFilePath] string file = "",
        [CallerLineNumber] int line = 0
    )
    {
        if (!actual)
            throw new TestFailure(message ?? "Expected true.", "true", "false", file, line);
    }

    public static void IsFalse(
        bool actual,
        string? message = null,
        [CallerFilePath] string file = "",
        [CallerLineNumber] int line = 0
    )
    {
        if (actual)
            throw new TestFailure(message ?? "Expected false.", "false", "true", file, line);
    }

    public static void Equal<T>(
        T expected,
        T actual,
        string? message = null,
        [CallerFilePath] string file = "",
        [CallerLineNumber] int line = 0
    )
    {
        if (!EqualityComparer<T>.Default.Equals(expected, actual))
            throw new TestFailure(message ?? "Values differ.", Format(expected), Format(actual), file, line);
    }

    public static void NotEqual<T>(
        T unexpected,
        T actual,
        string? message = null,
        [CallerFilePath] string file = "",
        [CallerLineNumber] int line = 0
    )
    {
        if (EqualityComparer<T>.Default.Equals(unexpected, actual))
            throw new TestFailure(
                message ?? "Values should differ.",
                $"not {Format(unexpected)}",
                Format(actual),
                file,
                line
            );
    }

    public static void Near(
        double expected,
        double actual,
        double tolerance,
        string? message = null,
        [CallerFilePath] string file = "",
        [CallerLineNumber] int line = 0
    )
    {
        if (!double.IsFinite(tolerance) || tolerance < 0)
            throw new ArgumentOutOfRangeException(nameof(tolerance), "Tolerance must be finite and nonnegative.");
        if (!double.IsFinite(expected) || !double.IsFinite(actual) || Math.Abs(expected - actual) > tolerance)
            throw new TestFailure(
                message ?? $"Values differ by more than {Format(tolerance)}.",
                Format(expected),
                Format(actual),
                file,
                line
            );
    }

    public static void SequenceEqual<T>(
        IEnumerable<T> expected,
        IEnumerable<T> actual,
        string? message = null,
        [CallerFilePath] string file = "",
        [CallerLineNumber] int line = 0
    )
    {
        ArgumentNullException.ThrowIfNull(expected);
        ArgumentNullException.ThrowIfNull(actual);
        using IEnumerator<T> left = expected.GetEnumerator();
        using IEnumerator<T> right = actual.GetEnumerator();
        for (int index = 0; ; index++)
        {
            bool hasLeft = left.MoveNext();
            bool hasRight = right.MoveNext();
            if (!hasLeft && !hasRight)
                return;
            if (hasLeft != hasRight || !EqualityComparer<T>.Default.Equals(left.Current, right.Current))
                throw new TestFailure(
                    message ?? $"Sequences differ at index {index}.",
                    hasLeft ? Format(left.Current) : "<end>",
                    hasRight ? Format(right.Current) : "<end>",
                    file,
                    line
                );
        }
    }

    public static TException Throws<TException>(
        Action action,
        [CallerFilePath] string file = "",
        [CallerLineNumber] int line = 0
    )
        where TException : Exception
    {
        ArgumentNullException.ThrowIfNull(action);
        try
        {
            action();
        }
        catch (Exception error) when (ScriptBridge.IsDispatchFatal(error))
        {
            throw;
        }
        catch (TException expected)
        {
            return expected;
        }
        catch (Exception actual)
        {
            throw new TestFailure(
                "Unexpected exception type.",
                typeof(TException).FullName,
                actual.GetType().FullName,
                file,
                line
            );
        }
        throw new TestFailure("Expected an exception.", typeof(TException).FullName, "<none>", file, line);
    }

    private static string Format<T>(T value) =>
        value switch
        {
            null => "null",
            IFormattable formattable => formattable.ToString(null, CultureInfo.InvariantCulture),
            _ => value.ToString() ?? "null",
        };
}
