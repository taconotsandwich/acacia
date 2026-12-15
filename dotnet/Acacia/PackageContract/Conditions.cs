using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;
using Microsoft.CodeAnalysis.CSharp.Syntax;

namespace Acacia.PackageContract;

internal sealed class Conditions
{
    public const int True = 1;
    public const int False = -1;
    private readonly List<int[]> _clauses =
    [
        [True],
    ];
    private readonly Dictionary<string, int> _variables = new(StringComparer.Ordinal);
    private readonly Dictionary<(int, int, bool), int> _nodes = [];
    private readonly Dictionary<(int, int), Dictionary<string, bool>?> _implications = [];
    private int _count = 1;

    public int Variable(string name)
    {
        if (!_variables.TryGetValue(name, out int id))
            _variables[name] = id = ++_count;
        return id;
    }

    public int And(int left, int right) => Combine(left, right, true);

    public int Or(int left, int right) => Combine(left, right, false);

    public int All(IEnumerable<int> values) => values.Aggregate(True, And);

    public int Any(IEnumerable<int> values) => values.Aggregate(False, Or);

    public void Require(int condition) => _clauses.Add([condition]);

    public void Dependency(int package, int dependency) => _clauses.Add([-package, dependency]);

    private int Combine(int left, int right, bool and)
    {
        int identity = and ? True : False;
        if (left == identity)
            return right;
        if (right == identity || left == right)
            return left;
        if (left == -identity || right == -identity || left == -right)
            return -identity;
        if (left > right)
            (left, right) = (right, left);
        if (_nodes.TryGetValue((left, right, and), out int existing))
            return existing;
        int result = ++_count;
        _nodes.Add((left, right, and), result);
        if (and)
        {
            _clauses.Add([-result, left]);
            _clauses.Add([-result, right]);
            _clauses.Add([result, -left, -right]);
        }
        else
        {
            _clauses.Add([result, -left]);
            _clauses.Add([result, -right]);
            _clauses.Add([-result, left, right]);
        }
        return result;
    }

    public int Parse(ExpressionSyntax expression, IReadOnlyDictionary<string, int> symbols) =>
        expression switch
        {
            IdentifierNameSyntax identifier => symbols.TryGetValue(identifier.Identifier.ValueText, out int value)
                ? value
                : Variable(identifier.Identifier.ValueText),
            LiteralExpressionSyntax literal when literal.IsKind(SyntaxKind.TrueLiteralExpression) => True,
            LiteralExpressionSyntax literal when literal.IsKind(SyntaxKind.FalseLiteralExpression) => False,
            ParenthesizedExpressionSyntax parenthesis => Parse(parenthesis.Expression, symbols),
            PrefixUnaryExpressionSyntax unary when unary.IsKind(SyntaxKind.LogicalNotExpression) => -Parse(
                unary.Operand,
                symbols
            ),
            BinaryExpressionSyntax binary when binary.IsKind(SyntaxKind.LogicalAndExpression) => And(
                Parse(binary.Left, symbols),
                Parse(binary.Right, symbols)
            ),
            BinaryExpressionSyntax binary when binary.IsKind(SyntaxKind.LogicalOrExpression) => Or(
                Parse(binary.Left, symbols),
                Parse(binary.Right, symbols)
            ),
            BinaryExpressionSyntax binary when binary.IsKind(SyntaxKind.EqualsExpression) => Equal(
                Parse(binary.Left, symbols),
                Parse(binary.Right, symbols)
            ),
            BinaryExpressionSyntax binary when binary.IsKind(SyntaxKind.NotEqualsExpression) => -Equal(
                Parse(binary.Left, symbols),
                Parse(binary.Right, symbols)
            ),
            _ => throw new InvalidOperationException($"Unsupported conditional expression: {expression}"),
        };

    private int Equal(int left, int right) => Or(And(left, right), And(-left, -right));

    public Dictionary<string, bool>? Counterexample(int source, int target)
    {
        if (source == False || target == True || source == target)
            return null;
        if (!_implications.TryGetValue((source, target), out Dictionary<string, bool>? result))
            _implications[(source, target)] = result = Witness(And(source, -target));
        return result;
    }

    public Dictionary<string, bool>? Witness(int condition, bool preferEnabled = false)
    {
        sbyte[] assignment = new sbyte[_count + 1];
        assignment[Math.Abs(condition)] = (sbyte)Math.Sign(condition);
        sbyte[]? solution = Solve(assignment, preferEnabled);
        return solution is null
            ? null
            : _variables.ToDictionary(
                pair => pair.Key,
                pair => solution[pair.Value] > 0 || (solution[pair.Value] == 0 && preferEnabled),
                StringComparer.Ordinal
            );
    }

    private sbyte[]? Solve(sbyte[] assignment, bool preferEnabled)
    {
        int branch;
        bool changed;
        do
        {
            changed = false;
            branch = 0;
            int shortest = int.MaxValue;
            foreach (int[] clause in _clauses)
            {
                int unset = 0,
                    candidate = 0;
                bool satisfied = false;
                foreach (int literal in clause)
                {
                    int value = assignment[Math.Abs(literal)] * Math.Sign(literal);
                    if (value > 0)
                    {
                        satisfied = true;
                        break;
                    }
                    if (value == 0)
                    {
                        unset++;
                        candidate = literal;
                    }
                }
                if (satisfied)
                    continue;
                if (unset == 0)
                    return null;
                if (unset == 1)
                {
                    assignment[Math.Abs(candidate)] = (sbyte)Math.Sign(candidate);
                    changed = true;
                }
                else if (unset < shortest)
                {
                    shortest = unset;
                    branch = Math.Abs(candidate);
                }
            }
        } while (changed);
        if (branch == 0)
            return assignment;
        foreach (sbyte value in preferEnabled ? new sbyte[] { 1, -1 } : new sbyte[] { -1, 1 })
        {
            sbyte[] attempt = (sbyte[])assignment.Clone();
            attempt[branch] = value;
            if (Solve(attempt, preferEnabled) is { } solution)
                return solution;
        }
        return null;
    }

    public bool Evaluate(int condition, IReadOnlyDictionary<string, bool> values)
    {
        Dictionary<int, bool> known = _variables.ToDictionary(
            pair => pair.Value,
            pair => values.GetValueOrDefault(pair.Key)
        );
        known[True] = true;
        return EvaluateNode(condition, known);
    }

    private bool EvaluateNode(int condition, Dictionary<int, bool> known)
    {
        if (condition < 0)
            return !EvaluateNode(-condition, known);
        if (known.TryGetValue(condition, out bool value))
            return value;
        var node = _nodes.First(pair => pair.Value == condition).Key;
        value = node.Item3
            ? EvaluateNode(node.Item1, known) && EvaluateNode(node.Item2, known)
            : EvaluateNode(node.Item1, known) || EvaluateNode(node.Item2, known);
        known[condition] = value;
        return value;
    }
}
