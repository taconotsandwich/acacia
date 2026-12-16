using System.Text;

namespace Acacia.Editor;

/// <summary>
/// What the editor code's sessions report, such as a failing hook, for the
/// editor Console. The native editor binds the sink before it loads the code,
/// and a report may come from any thread. Unbound, as in tests, reports go
/// to the managed standard error.
/// </summary>
internal static unsafe class EditorReports
{
    // The native sink's levels.
    private const int WarningLevel = 1;
    private const int ErrorLevel = 2;

    private static nint _sink;

    internal static void Bind(delegate* unmanaged[Cdecl]<int, byte*, int, void> callback) =>
        Volatile.Write(ref _sink, (nint)callback);

    public static void Warn(string message) => Report(WarningLevel, message);

    public static void Error(string message) => Report(ErrorLevel, message);

    private static void Report(int level, string message)
    {
        var callback = Volatile.Read(ref _sink);
        if (callback == 0)
        {
            Console.Error.WriteLine(message);
            return;
        }

        var report = (delegate* unmanaged[Cdecl]<int, byte*, int, void>)callback;
        var bytes = Encoding.UTF8.GetBytes(message);
        fixed (byte* text = bytes)
        {
            report(level, text, bytes.Length);
        }
    }
}
