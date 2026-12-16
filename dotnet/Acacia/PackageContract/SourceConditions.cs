using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;
using Microsoft.CodeAnalysis.CSharp.Syntax;

namespace Acacia.PackageContract;

internal sealed class SourceConditions
{
    public string Path { get; }
    public string Text { get; }
    private readonly List<(int Start, int Condition)> _regions = [];
    public IEnumerable<int> Guards => _regions.Select(region => region.Condition).Distinct();

    public SourceConditions(SourceInput input, Conditions logic, IReadOnlyDictionary<string, int> symbols)
    {
        Path = input.Path;
        Text = File.ReadAllText(Path);
        int source = logic.All(
            input.Requirements.Select(clause => logic.Any(clause.Select(package => symbols[package])))
        );
        if (input.EditorOnly)
            source = logic.And(source, logic.Variable("ACACIA_EDITOR"));
        Dictionary<string, int> local = new(symbols, StringComparer.Ordinal);
        Stack<(int Parent, int Seen)> stack = [];
        int current = Conditions.True;
        _regions.Add((0, source));
        SyntaxTree tree = CSharpSyntaxTree.ParseText(Text, path: Path);
        foreach (
            DirectiveTriviaSyntax directive in tree.GetRoot()
                .DescendantTrivia(descendIntoTrivia: true)
                .Select(trivia => trivia.GetStructure())
                .OfType<DirectiveTriviaSyntax>()
        )
        {
            switch (directive)
            {
                case IfDirectiveTriviaSyntax start:
                    int test = logic.Parse(start.Condition, local);
                    stack.Push((current, test));
                    current = logic.And(current, test);
                    break;
                case ElifDirectiveTriviaSyntax alternate:
                    var previous = stack.Pop();
                    int alternative = logic.Parse(alternate.Condition, local);
                    current = logic.All([previous.Parent, -previous.Seen, alternative]);
                    stack.Push((previous.Parent, logic.Or(previous.Seen, alternative)));
                    break;
                case ElseDirectiveTriviaSyntax:
                    var branch = stack.Peek();
                    current = logic.And(branch.Parent, -branch.Seen);
                    break;
                case EndIfDirectiveTriviaSyntax:
                    current = stack.Pop().Parent;
                    break;
                case DefineDirectiveTriviaSyntax define:
                    local[define.Name.ValueText] = logic.Or(
                        current,
                        local.GetValueOrDefault(define.Name.ValueText, logic.Variable(define.Name.ValueText))
                    );
                    break;
                case UndefDirectiveTriviaSyntax undefine:
                    local[undefine.Name.ValueText] = logic.And(
                        -current,
                        local.GetValueOrDefault(undefine.Name.ValueText, logic.Variable(undefine.Name.ValueText))
                    );
                    break;
            }
            _regions.Add((directive.FullSpan.End, logic.And(source, current)));
        }
        if (stack.Count != 0)
            throw new InvalidOperationException($"Unbalanced conditionals in {Path}");
    }

    public int At(int position)
    {
        int low = 0,
            high = _regions.Count;
        while (low + 1 < high)
        {
            int middle = (low + high) / 2;
            if (_regions[middle].Start <= position)
                low = middle;
            else
                high = middle;
        }
        return _regions[low].Condition;
    }
}
