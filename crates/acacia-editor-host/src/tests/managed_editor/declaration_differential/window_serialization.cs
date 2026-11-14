using System;
using System.Collections.Generic;
using Acacia.Editor;
using Acacia.Editor.Windows;
using Acacia.Engine;

public interface INode { }

[Serializable]
public sealed class Graph : INode
{
    [SerializeField] private string label = "default";
    [Reference] public INode Next = null!;
    public void Rename(string value) => label = value;
    public string Label => label;
}

[Serializable]
public struct Record
{
    [SerializeField] private int hidden;
    public Record(int value) => hidden = value;
    public int Hidden => hidden;
}

[Serializable]
public sealed class Row
{
    public int[] Cells = Array.Empty<int>();
}

public abstract class CodecBase : EditorWindow
{
    [SerializeField] private int inherited = 7;
    public int Inherited => inherited;
    public void SetInherited(int value) => inherited = value;
}

[EditorWindow("codec")]
public sealed class CodecWindow : CodecBase
{
    public int Value = 1;
    [Reference, SerializeField] private INode graph = new Graph();
    [Reference] public INode Alias = null!;
    [Reference] public List<INode> Nodes = new();
    [Reference] public Dictionary<string, INode> Lookup = new();
    public int[] Numbers = new[] { 1, 2, 3 };
    public Record Record;
    public Record? Optional;
    public List<Row> Rows = new();
    public HashSet<string> Tags = new(StringComparer.OrdinalIgnoreCase);
    public Guid Guid;
    public DayOfWeek Day;
    public string? Empty;
    [NonSerialized] public int Transient;

    private Graph Root => (Graph)graph;

    [MenuItem("Tests/Set Fields")]
    public static void SetFields()
    {
        var w = EditorWindows.Open<CodecWindow>();
        w.Value = 42;
        w.SetInherited(9);
        w.Root.Rename("private");
        w.Root.Next = w.graph;
        w.Alias = w.graph;
        w.Nodes.Add(w.graph);
        w.Lookup.Add("same", w.graph);
        w.Record = new Record(17);
        w.Optional = new Record(19);
        w.Rows.Add(new Row { Cells = new[] { 23 } });
        w.Tags.Add("UPPER");
        w.Guid = new Guid("c1be7fb5-29eb-4937-b18f-34d58b1f4e28");
        w.Day = DayOfWeek.Friday;
        w.Transient = 0;
    }

    [MenuItem("Tests/Read Fields")]
    public static void ReadFields()
    {
        var w = EditorWindows.Open<CodecWindow>();
        System.IO.File.WriteAllText(MARKER,
            $"{w.Value}|{w.Root.Label}|{ReferenceEquals(w.Root.Next, w.graph)}|" +
            $"{ReferenceEquals(w.Alias, w.graph)}|{w.Nodes.Count == 1 && ReferenceEquals(w.Nodes[0], w.graph)}|" +
            $"{w.Lookup.TryGetValue("same", out var node) && ReferenceEquals(node, w.graph)}|{w.Inherited}|{w.Numbers.Length}|{Leaves(w)}");
    }

    private static bool Leaves(CodecWindow w) =>
        w.Record.Hidden == 17 && w.Optional?.Hidden == 19 && w.Rows[0].Cells[0] == 23 &&
        w.Tags.Contains("upper") && w.Guid == new Guid("c1be7fb5-29eb-4937-b18f-34d58b1f4e28") &&
        w.Empty is null && w.Day == DayOfWeek.Friday;
}
