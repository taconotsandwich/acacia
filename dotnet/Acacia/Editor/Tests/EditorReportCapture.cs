using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Text;

namespace Acacia.Editor.Tests;

/// <summary>
/// Binds the editor report sink, as the native editor does for its Console,
/// and keeps the errors reported until it is disposed.
/// </summary>
internal sealed unsafe class EditorReportCapture : IDisposable
{
    private const int ErrorLevel = 2;
    private static readonly List<string> Reported = new();

    public EditorReportCapture()
    {
        lock (Reported)
            Reported.Clear();
        EditorReports.Bind(&Receive);
    }

    public IReadOnlyList<string> Errors
    {
        get
        {
            lock (Reported)
                return Reported.ToArray();
        }
    }

    public void Dispose() => EditorReports.Bind(null);

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static void Receive(int level, byte* text, int length)
    {
        if (level != ErrorLevel)
            return;
        string message = Encoding.UTF8.GetString(text, length);
        lock (Reported)
            Reported.Add(message);
    }
}
