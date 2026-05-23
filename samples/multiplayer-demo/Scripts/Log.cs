// Simple stdout logger so the demo's emissions read cleanly when two
// processes are piped side-by-side. Prefixes every line with a wall-clock
// timestamp + process role so a grep over a combined log can recover the
// session sequence.

using System;
using System.Threading;

namespace Acacia.Samples.MultiplayerDemo;

public static class Log
{
    private static readonly object _gate = new();
    public static string Role = "demo";

    public static void Info(string message) => Write("INFO ", message);
    public static void Warn(string message) => Write("WARN ", message);
    public static void Error(string message) => Write("ERR  ", message);

    private static void Write(string level, string message)
    {
        string ts = DateTime.UtcNow.ToString("HH:mm:ss.fff");
        int tid = Thread.CurrentThread.ManagedThreadId;
        lock (_gate)
        {
            Console.WriteLine($"{ts} {level} [{Role}#{tid:D2}] {message}");
        }
    }
}
