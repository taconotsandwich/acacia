namespace ScriptPackageAssembly;

/// <summary>The library code the reload tests edit, through <c>EDITED_LIBRARY</c>.</summary>
public static class EditedLibrary
{
#if EDITED_LIBRARY
    public static string Answer() => "edited library";
#else
    public static string Answer() => "library";
#endif
}
