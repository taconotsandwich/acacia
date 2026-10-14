#nullable enable
using System.Numerics;
using System.Text.Json;

namespace Acacia.Engine.Animation3D;

public sealed record AnimationParameterSnapshot(
    IReadOnlyList<float> Floats, IReadOnlyList<bool> Bools, IReadOnlyList<int> Ints,
    IReadOnlyList<bool> Triggers, IReadOnlyList<Vector3> Vectors, ulong Revision);
public sealed record AnimationTransitionSnapshot(
    ushort Index, ushort Target, float? TargetNormalizedTime, float Progress, bool Frozen);
public sealed record AnimationStateMachineSnapshot(
    ushort Node, ushort State, float? NormalizedTime, AnimationTransitionSnapshot? Transition);
public sealed record AnimationClipSampleSnapshot(AssetId Clip, float PreviousCursor, float Cursor, float Weight);
public sealed record MotionCandidateSnapshot(
    ulong Frame, ushort ClipIndex, float Time, float Cost, IReadOnlyList<float> GroupCosts);
public sealed record MotionQuerySnapshot(
    IReadOnlyList<float> Features, IReadOnlyList<MotionCandidateSnapshot> Candidates,
    bool Accepted, float SecondsSinceQuery);
public sealed record MotionMatchSnapshot(
    ushort Node, AssetId Database, ushort ClipIndex, float Cursor, MotionQuerySnapshot? Query);

/// <summary>Detached diagnostic data from the last recorded evaluation, not restorable state.</summary>
public sealed record AnimatorDiagnosticsSnapshot(
    AssetId Graph, AnimationParameterSnapshot Parameters,
    IReadOnlyList<AnimationStateMachineSnapshot> StateMachines,
    IReadOnlyList<AnimationClipSampleSnapshot> Clips,
    IReadOnlyList<MotionMatchSnapshot> MotionMatches)
{
    // Explicit parsing has no reflection or NativeAOT metadata requirement.
    internal static AnimatorDiagnosticsSnapshot Parse(ReadOnlyMemory<byte> bytes)
    {
        using var document = JsonDocument.Parse(bytes);
        var root = document.RootElement;
        var parameters = root.GetProperty("parameters");
        return new(Id(root, "graph"), new(
            Array(parameters, "floats", static v => v.GetSingle()),
            Array(parameters, "bools", static v => v.GetBoolean()),
            Array(parameters, "ints", static v => v.GetInt32()),
            Array(parameters, "triggers", static v => v.GetBoolean()),
            Array(parameters, "vec3s", static v => new Vector3(v[0].GetSingle(), v[1].GetSingle(), v[2].GetSingle())),
            parameters.GetProperty("revision").GetUInt64()),
            Array(root, "state_machines", ReadState), Array(root, "clips", ReadClip),
            Array(root, "motion_matches", ReadMotion));
    }

    private static AnimationStateMachineSnapshot ReadState(JsonElement value) => new(
        value.GetProperty("node").GetUInt16(), value.GetProperty("state").GetUInt16(),
        OptionalFloat(value, "normalized_time"), Optional(value, "transition", static transition => new AnimationTransitionSnapshot(
            transition.GetProperty("index").GetUInt16(), transition.GetProperty("target").GetUInt16(),
            OptionalFloat(transition, "target_normalized_time"), transition.GetProperty("progress").GetSingle(),
            transition.GetProperty("frozen").GetBoolean())));

    private static AnimationClipSampleSnapshot ReadClip(JsonElement value) => new(
        Id(value, "clip_id"), value.GetProperty("previous_cursor").GetSingle(),
        value.GetProperty("cursor").GetSingle(), value.GetProperty("weight").GetSingle());

    private static MotionMatchSnapshot ReadMotion(JsonElement value) => new(
        value.GetProperty("node").GetUInt16(), Id(value, "database"),
        value.GetProperty("clip_index").GetUInt16(), value.GetProperty("cursor").GetSingle(),
        Optional(value, "query", static query => new MotionQuerySnapshot(
            Array(query, "features", static v => v.GetSingle()),
            Array(query, "candidates", static candidate => new MotionCandidateSnapshot(
                candidate.GetProperty("frame").GetUInt64(), candidate.GetProperty("clip_index").GetUInt16(),
                candidate.GetProperty("time").GetSingle(), candidate.GetProperty("cost").GetSingle(),
                Array(candidate, "group_costs", static v => v.GetSingle()))),
            query.GetProperty("accepted").GetBoolean(), query.GetProperty("seconds_since_query").GetSingle())));

    private static AssetId Id(JsonElement value, string key) => new(value.GetProperty(key).GetGuid());
    private static float? OptionalFloat(JsonElement value, string key) =>
        value.GetProperty(key).ValueKind == JsonValueKind.Null ? null : value.GetProperty(key).GetSingle();
    private static T? Optional<T>(JsonElement value, string key, Func<JsonElement, T> read) where T : class =>
        value.GetProperty(key).ValueKind == JsonValueKind.Null ? null : read(value.GetProperty(key));
    private static IReadOnlyList<T> Array<T>(JsonElement value, string key, Func<JsonElement, T> read)
    {
        var source = value.GetProperty(key);
        var result = new T[source.GetArrayLength()];
        int index = 0;
        foreach (var item in source.EnumerateArray()) result[index++] = read(item);
        return System.Array.AsReadOnly(result);
    }
}
