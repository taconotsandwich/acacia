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
    private const int WarningLevel = 1;
    private const int ErrorLevel = 2;
    private static readonly List<string> ReportedWarnings = new();
    private static readonly List<string> Reported = new();

    public EditorReportCapture()
    {
        lock (Reported)
        {
            ReportedWarnings.Clear();
            Reported.Clear();
        }
        EditorReports.Bind(&Receive);
    }

    public IReadOnlyList<string> Warnings
    {
        get
        {
            lock (Reported)
                return ReportedWarnings.ToArray();
        }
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
        if (level is not (WarningLevel or ErrorLevel))
            return;
        string message = Encoding.UTF8.GetString(text, length);
        lock (Reported)
        {
            if (level == WarningLevel)
                ReportedWarnings.Add(message);
            else
                Reported.Add(message);
        }
    }
}
