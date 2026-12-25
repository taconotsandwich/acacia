using System.Diagnostics;
using System.Runtime.CompilerServices;
using Acacia.Engine;
using ScriptPackageAssembly;

namespace ScriptTestAssembly;

/// <summary>
/// The script the reload tests edit. <c>EDITED_SCRIPT_CODE</c> changes what its Awake writes,
/// and <c>EDITED_LIBRARY</c> what the library it calls answers.
/// </summary>
public partial class EditedScript : AcaciaScript, IAwake, IUpdate
{
    /// <summary>What each Awake of this script ran, in play and after each reload.</summary>
    public string Ran = "";

    /// <summary>Whether the symbols of the last Awake name the line it was written on.</summary>
    public bool NamesItsLine;

    public int Updates;

    public void Awake()
    {
#if EDITED_SCRIPT_CODE
        string code = "edited script";
        Ran += $"{code} with {EditedLibrary.Answer()}; ";
#else
        Ran += $"script with {EditedLibrary.Answer()}; ";
#endif
        (StackFrame here, int line) = (new StackFrame(needFileInfo: true), Line());
        NamesItsLine = Path.GetFileName(here.GetFileName()) == "EditedScript.cs" && here.GetFileLineNumber() == line;
    }

    public void Update()
    {
        Updates++;
    }

    private static int Line([CallerLineNumber] int line = 0) => line;
}
