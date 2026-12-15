namespace Acacia.Editor;

/// <summary>The native editor host's dispatch callback, or null when none is bound.</summary>
internal unsafe delegate delegate* unmanaged[Cdecl]<byte*, int, byte*, int, int> EditorHostDispatchSource();
