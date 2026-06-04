using System.Diagnostics;
using System.Numerics;
using System.Runtime.CompilerServices;

namespace Acacia.Engine;

/// <summary>
/// Provides logging and debug drawing utilities for gameplay scripts.
/// </summary>
public static class Debug
{
    /// <summary>
    /// Log an informational message to the engine log sink.
    /// </summary>
    [Conditional("ACACIA_DEBUG")]
    public static void Log(
        object? message,
        string category = "General",
        [CallerFilePath] string file = "",
        [CallerLineNumber] int line = 0)
    {
        LogInternal(0, message?.ToString() ?? "null", category, file, RequireNonNegativeLine(line), 0);
    }

    /// <summary>
    /// Log a warning message to the engine log sink.
    /// </summary>
    [Conditional("ACACIA_DEBUG")]
    public static void LogWarning(
        object? message,
        string category = "General",
        [CallerFilePath] string file = "",
        [CallerLineNumber] int line = 0)
    {
        LogInternal(1, message?.ToString() ?? "null", category, file, RequireNonNegativeLine(line), 0);
    }

    /// <summary>
    /// Log an error message to the engine log sink. Not conditional -- errors
    /// are always reported, even in release builds.
    /// </summary>
    public static void LogError(
        object? message,
        string category = "General",
        [CallerFilePath] string file = "",
        [CallerLineNumber] int line = 0)
    {
        LogInternal(2, message?.ToString() ?? "null", category, file, RequireNonNegativeLine(line), 0);
    }

    /// <summary>
    /// Assert a condition. If false, logs an Assert-level message.
    /// </summary>
    public static void Assert(
        bool condition,
        string message = "Assertion failed",
        [CallerFilePath] string file = "",
        [CallerLineNumber] int line = 0)
    {
        if (!condition)
        {
            LogInternal(4, message ?? "null", "Assert", file, RequireNonNegativeLine(line), 0);
        }
    }

    /// <summary>
    /// Log a warning unconditionally (not gated by ACACIA_DEBUG).
    /// Used by internal engine systems like hot-reload that must always report issues.
    /// </summary>
    internal static void LogWarningAlways(string message, string category = "HotReload")
    {
        LogInternal(1, message, category, "", 0, 0);
    }

    private static bool _nativeAvailable = true;

    private static unsafe void LogInternal(
        byte level, string message, string category,
        string file, uint line, ulong contextEntity)
    {
        RuntimeReferenceGuards.RequireName(category, nameof(category));
        message ??= string.Empty;
        file ??= string.Empty;

        if (!_nativeAvailable)
        {
            Console.Error.WriteLine($"[{category}] {message}");
            return;
        }

        try
        {
            byte[] msgBytes = RuntimeReferenceGuards.StrictUtf8.GetBytes(message);
            byte[] catBytes = RuntimeReferenceGuards.StrictUtf8.GetBytes(category);
            byte[] fileBytes = RuntimeReferenceGuards.StrictUtf8.GetBytes(file);
            fixed (byte* msgPtr = msgBytes)
            fixed (byte* catPtr = catBytes)
            fixed (byte* filePtr = fileBytes)
            {
                NativeMethods.acacia_debug_log(
                    level,
                    (IntPtr)msgPtr, msgBytes.Length,
                    (IntPtr)catPtr, catBytes.Length,
                    (IntPtr)filePtr, fileBytes.Length,
                    line,
                    contextEntity);
            }
        }
        catch (DllNotFoundException)
        {
            _nativeAvailable = false;
            Console.Error.WriteLine($"[{category}] {message}");
        }
    }

    private static uint RequireNonNegativeLine(int line)
    {
        if (line < 0)
            throw new ArgumentOutOfRangeException(nameof(line), line, $"{nameof(line)} must be non-negative.");
        return (uint)line;
    }

    /// <summary>
    /// Draw a colored debug line for the specified duration.
    /// </summary>
    public static void DrawLine(Vector3 from, Vector3 to, Color color, float duration = 0f)
    {
        RuntimeReferenceGuards.RequireFinite(from, nameof(from));
        RuntimeReferenceGuards.RequireFinite(to, nameof(to));
        RuntimeReferenceGuards.RequireFiniteUnitColor(new Vector4(color.R, color.G, color.B, color.A), nameof(color));
        duration = RuntimeReferenceGuards.RequireNonNegative(duration, nameof(duration));
        var ffiFrom = new Vec3 { X = from.X, Y = from.Y, Z = from.Z };
        var ffiTo = new Vec3 { X = to.X, Y = to.Y, Z = to.Z };
        var ffiColor = new FfiColor { R = color.R, G = color.G, B = color.B, A = color.A };
        NativeMethods.acacia_debug_draw_line(ffiFrom, ffiTo, ffiColor, duration);
    }

    /// <summary>
    /// Draw a colored ray from an origin point in the scene view.
    /// </summary>
    public static void DrawRay(Vector3 origin, Vector3 direction, Color color, float duration = 0f)
    {
        DrawLine(origin, origin + direction, color, duration);
    }
}
