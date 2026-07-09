#nullable enable
using System.Numerics;
using System.Threading;
using System.Threading.Tasks;

namespace Acacia.Engine;

/// <summary>3D navigation queries using XYZ world coordinates.</summary>
public static class NavMesh3D
{
    public static NavPath FindPath(Vector3 start, Vector3 goal, int agentTypeId = 0) =>
        NavMesh.FindPath(start, goal, agentTypeId);

    public static Task<NavPath> FindPathAsync(
        Vector3 start,
        Vector3 goal,
        int agentTypeId = 0,
        CancellationToken cancellationToken = default) =>
        NavMesh.FindPathAsync(start, goal, agentTypeId, cancellationToken);

    public static bool SamplePosition(
        Vector3 worldPos,
        float maxDistance,
        out NavMeshHit result,
        int agentTypeId = 0) =>
        NavMesh.SamplePosition(worldPos, maxDistance, out result, agentTypeId);

    public static bool IsReachable(Vector3 start, Vector3 goal, int agentTypeId = 0) =>
        NavMesh.IsReachable(start, goal, agentTypeId);

    public static bool Raycast(Vector3 start, Vector3 end, out NavMeshHit hit, int agentTypeId = 0) =>
        NavMesh.Raycast(start, end, out hit, agentTypeId);

    public static void SetAreaCost(int areaIndex, float cost) =>
        NavMesh.SetAreaCost(areaIndex, cost);

    public static void SetAreaCost(int agentTypeId, int areaIndex, float cost) =>
        NavMesh.SetAreaCost(agentTypeId, areaIndex, cost);

    public static float GetAreaCost(int areaIndex) => NavMesh.GetAreaCost(areaIndex);

    public static float GetAreaCost(int agentTypeId, int areaIndex) =>
        NavMesh.GetAreaCost(agentTypeId, areaIndex);
}
