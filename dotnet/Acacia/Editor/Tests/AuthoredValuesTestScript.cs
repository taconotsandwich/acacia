using System.Numerics;
using Acacia.Engine;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Rendering;
using Acacia.Engine.Serialization;

namespace Acacia.Editor.Tests;

[Serializable]
public struct AuthoredValuesSettings
{
    public int Count;
    public float Scale;
}

[Serializable]
public struct AuthoredValuesInner
{
    public int Depth;
    public string Tag;
}

[Serializable]
public struct AuthoredValuesStage
{
    public string Label;
    public float Threshold;
    public AuthoredValuesInner Inner;
}

[Serializable]
public sealed class AuthoredValuesProfile
{
    [FormerlyNamed("OldCount", "LegacyCount")]
    public int Count = 11;

    public float Scale = 4.5f;

    [SerializeField]
    private int _secret = 7;

    [NonSerialized]
    public int Scratch = 99;

    private int _ignored = 13;

    public AuthoredValuesInner Inner = new() { Depth = 2, Tag = "init" };

    public int Secret => _secret;

    public int Ignored => _ignored;

    public void SetPrivateValues(int secret, int ignored)
    {
        _secret = secret;
        _ignored = ignored;
    }
}

/// <summary>The script the authored value tests read; abstract, so nothing registers it.</summary>
public abstract class AuthoredValuesTestScript : AcaciaScript
{
    public float Speed;
    public double Weight;
    public Vector2 Offset;
    public Quaternion Turn;
    public Color Tint;
    public AuthoredValuesMode Mode;
    public AuthoredValuesLayers Layers;
    public RenderLayerMask Mask;
    public AssetId IconId;
    public AssetRef<TextureAsset> Icon;
    public Node? FollowTarget;
    public int[] Scores = Array.Empty<int>();
    public List<Vector2> Waypoints = new();
    public AuthoredValuesSettings Settings;
    public List<AuthoredValuesStage> Stages = new();
    public AuthoredValuesStage[] StageArray = Array.Empty<AuthoredValuesStage>();
    public AuthoredValuesProfile Profile = new();
}
