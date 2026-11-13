using System;
using Acacia.Engine;

namespace ScriptTestAssembly;

[Serializable]
public struct RenamedVitals
{
    [FormerlyNamed("hp")] public int Health;
}

/// <summary>Native fields renamed with <c>[FormerlyNamed]</c>, for scenes that still store the old keys.</summary>
public partial class RenamedFieldsScript : AcaciaScript
{
    [FormerlyNamed("OldLevel")] public int Level;
    [FormerlyNamed("OldTitle")] public string Title = "";
    [FormerlyNamed("OldVitals")] public RenamedVitals Vitals;
    [FormerlyNamed("OldScore")] public int Score;
}
