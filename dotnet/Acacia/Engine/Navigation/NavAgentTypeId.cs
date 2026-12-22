namespace Acacia.Engine.Navigation;

/// <summary>
/// Names an agent type: the navmesh layer its agents bake into and find paths
/// over. The default, 0, is the built-in humanoid type.
/// </summary>
public readonly record struct NavAgentTypeId(uint Value);
