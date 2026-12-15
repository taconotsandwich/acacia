namespace Acacia.Editor;

/// <summary>
/// Checks that the editor code a reload replaced really unloads. Anything
/// that still references its load context, most often a static event in a
/// shared assembly, a cache, a thread or a timer, keeps that code and every
/// assembly it loaded in memory, and each such reload adds another copy.
/// </summary>
internal static class EditorCodeUnloadWatch
{
    private const int Rounds = 10;
    private static readonly TimeSpan RoundDelay = TimeSpan.FromMilliseconds(100);

    // The load contexts that outlived their reload, held weakly.
    private static readonly List<WeakReference> Leaked = new();

    /// <summary>
    /// Off the reload path, collect for about a second, and call
    /// <paramref name="warn"/> once if <paramref name="unloaded"/> is still alive.
    /// </summary>
    public static Task Watch(WeakReference unloaded, Action<string> warn) =>
        Task.Run(async () =>
        {
            for (var round = 0; round < Rounds && unloaded.IsAlive; round++)
            {
                await Task.Delay(RoundDelay);
                GC.Collect();
                GC.WaitForPendingFinalizers();
                GC.Collect();
            }

            if (!unloaded.IsAlive)
            {
                return;
            }

            int older;
            lock (Leaked)
            {
                Leaked.RemoveAll(context => !context.IsAlive);
                older = Leaked.Count;
                Leaked.Add(unloaded);
            }

            try
            {
                warn(Message(older));
            }
            catch (Exception error)
            {
                Console.Error.WriteLine("Acacia editor could not report editor code that stayed loaded: " + error);
            }
        });

    internal static string Message(int older)
    {
        var message =
            "The previous editor code is still loaded after a reload. Something still references it, "
            + "most often a static event, a cache, a thread or a timer. Editor memory grows with each "
            + "reload while old editor code stays loaded.";
        return older switch
        {
            0 => message,
            1 => message + " Code from 1 earlier reload is also still loaded.",
            _ => message + $" Code from {older} earlier reloads is also still loaded.",
        };
    }
}
