using System;
using Acacia.Engine;

namespace ScriptTestAssembly;

[Serializable]
public struct RenamedVitals
{
    [FormerlyNamed("hp")] public int Health;
}

[Serializable]
public struct RenamedPoint
{
    [FormerlyNamed("x")] public int X;
    public int Y;
}

public interface IRenamedAbility
{
}

[Serializable]
public sealed class RenamedAbility : IRenamedAbility
{
    [FormerlyNamed("Strength")] public int Power;
    [FormerlyNamed("Label")] public string Name = "";
}

/// <summary>
/// A script and native fields renamed with <c>[FormerlyNamed]</c>, for scenes that still store
/// the old script name or the old keys.
/// </summary>
[FormerlyNamed("ScriptTestAssembly.FormerFieldsScript")]
public partial class RenamedFieldsScript : AcaciaScript
{
    [FormerlyNamed("OldLevel")] public int Level;
    [FormerlyNamed("OldTitle")] public string Title = "";
    [FormerlyNamed("OldVitals")] public RenamedVitals Vitals;
    [FormerlyNamed("OldScore")] public int Score;
    [FormerlyNamed("OldPoints")] public List<RenamedPoint> Points = new();
    [Reference] public IRenamedAbility? Ability;
}
