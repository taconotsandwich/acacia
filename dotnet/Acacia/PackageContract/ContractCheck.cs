using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;
using Microsoft.CodeAnalysis.CSharp.Syntax;

namespace Acacia.PackageContract;

internal sealed class ContractCheck
{
    private readonly ContractInput _input;
    private readonly Conditions _logic = new();
    private readonly Dictionary<string, SourceConditions> _sources;
    private readonly Dictionary<string, int> _symbols = new(StringComparer.Ordinal);
    private readonly Dictionary<string, int> _declarations = new(StringComparer.Ordinal);
    private readonly Dictionary<string, int> _locals = new(StringComparer.Ordinal);
    private readonly Dictionary<string, Finding> _findings = new(StringComparer.Ordinal);
    private int _references;

    private ContractCheck(ContractInput input)
    {
        _input = input;
        foreach (PackageInput package in input.Packages)
        {
            int variable = _logic.Variable(package.Define);
            _symbols.Add(package.Id, variable);
            _symbols.Add(package.Define, variable);
            if (package.Required)
                _logic.Require(variable);
        }
        foreach (PackageInput package in input.Packages)
        foreach (string dependency in package.Requires)
            _logic.Dependency(_symbols[package.Id], _symbols[dependency]);
        _symbols["ACACIA_ENGINE_PACKAGE_FILTERED"] = Conditions.True;
        _sources = input
            .Sources.Select(source => new SourceConditions(source, _logic, _symbols))
            .ToDictionary(source => source.Path, StringComparer.Ordinal);
        if (_symbols.TryGetValue("acacia-editor", out int editor))
            _logic.Dependency(_logic.Variable("ACACIA_EDITOR"), editor);
    }

    public static ContractReport Run(ContractInput input) => new ContractCheck(input).Run();

    private ContractReport Run()
    {
        List<Dictionary<string, bool>> contexts = [];
        int[] guards = _sources.Values.SelectMany(source => source.Guards).Distinct().ToArray();
        foreach (int guard in guards.Prepend(Conditions.True))
        {
            if (contexts.Any(context => _logic.Evaluate(guard, context)))
                continue;
            if (_logic.Witness(guard, preferEnabled: true) is { } context)
                contexts.Add(context);
        }
        // Bind every satisfiable lexical branch. Dependency implications are checked
        // symbolically over all package selections, independently of these contexts.
        Console.WriteLine($"Binding {contexts.Count} conditional source contexts.");
        var compilations = contexts.Select(context => (Context: context, Compilation: Compile(context))).ToArray();
        foreach (var item in compilations)
            CollectDeclarations(item.Compilation);
        foreach (GeneratedInput generated in _input.GeneratedTypes ?? [])
        {
            if (_declarations.ContainsKey($"T:{generated.Name}"))
                throw new InvalidOperationException(
                    $"Generated ownership cannot override an authored type: {generated.Name}"
                );
            if (!compilations.Any(item => item.Compilation.GetTypeByMetadataName(generated.Name) is not null))
                throw new InvalidOperationException($"Cataloged generated type does not exist: {generated.Name}");
            AddDeclaration(
                $"T:{generated.Name}",
                _logic.All(
                    generated.Requirements.Select(clause => _logic.Any(clause.Select(package => _symbols[package])))
                )
            );
        }
        for (int index = 0; index < compilations.Length; index++)
        {
            Console.WriteLine($"Checking reference implications in context {index + 1}/{compilations.Length}.");
            CheckReferences(compilations[index].Compilation, compilations[index].Context, guards);
        }
        return new(
            true,
            _sources.Count,
            contexts.Count,
            _references,
            _findings
                .Values.OrderBy(finding => finding.Path, StringComparer.Ordinal)
                .ThenBy(finding => finding.Line)
                .ThenBy(finding => finding.Reference, StringComparer.Ordinal)
                .ToList()
        );
    }

    private CSharpCompilation Compile(Dictionary<string, bool> context)
    {
        var result = CompilerContext.Bind(_sources.Values, context);
        foreach (
            Diagnostic error in result.Diagnostics.Where(diagnostic => diagnostic.Severity == DiagnosticSeverity.Error)
        )
            AddFinding("generator-contract", error.Location, error.ToString(), context);
        return result.Compilation;
    }

    private void CollectDeclarations(CSharpCompilation compilation)
    {
        foreach (SyntaxTree tree in compilation.SyntaxTrees)
        {
            if (!_sources.TryGetValue(tree.FilePath, out SourceConditions? source))
                continue;
            SemanticModel model = compilation.GetSemanticModel(tree);
            foreach (SyntaxNode node in tree.GetRoot().DescendantNodes())
            {
                if (
                    node
                    is not (
                        BaseTypeDeclarationSyntax
                        or DelegateDeclarationSyntax
                        or BaseMethodDeclarationSyntax
                        or BasePropertyDeclarationSyntax
                        or EnumMemberDeclarationSyntax
                        or VariableDeclaratorSyntax
                        or SingleVariableDesignationSyntax
                        or ForEachStatementSyntax
                        or CatchDeclarationSyntax
                        or LocalFunctionStatementSyntax
                    )
                )
                    continue;
                ISymbol? symbol = model.GetDeclaredSymbol(node);
                if (symbol is null)
                    continue;
                int availability = source.At(DeclarationPosition(node));
                if (IsLocal(symbol))
                {
                    string local = LocalKey(symbol);
                    _locals[local] = _logic.Or(_locals.GetValueOrDefault(local, Conditions.False), availability);
                    continue;
                }
                AddDeclaration(Key(symbol), availability);
                if (symbol is INamedTypeSymbol)
                    for (
                        INamespaceSymbol? space = symbol.ContainingNamespace;
                        space is { IsGlobalNamespace: false };
                        space = space.ContainingNamespace
                    )
                        AddDeclaration(Key(space), availability);
            }
        }
    }

    private void AddDeclaration(string key, int availability) =>
        _declarations[key] = _logic.Or(_declarations.GetValueOrDefault(key, Conditions.False), availability);

    private static int DeclarationPosition(SyntaxNode node) =>
        node switch
        {
            BaseTypeDeclarationSyntax type => type.Identifier.SpanStart,
            DelegateDeclarationSyntax type => type.Identifier.SpanStart,
            MethodDeclarationSyntax method => method.Identifier.SpanStart,
            ConstructorDeclarationSyntax constructor => constructor.Identifier.SpanStart,
            DestructorDeclarationSyntax destructor => destructor.Identifier.SpanStart,
            PropertyDeclarationSyntax property => property.Identifier.SpanStart,
            EventDeclarationSyntax eventDeclaration => eventDeclaration.Identifier.SpanStart,
            IndexerDeclarationSyntax indexer => indexer.ThisKeyword.SpanStart,
            OperatorDeclarationSyntax operation => operation.OperatorToken.SpanStart,
            ConversionOperatorDeclarationSyntax conversion => conversion.ImplicitOrExplicitKeyword.SpanStart,
            VariableDeclaratorSyntax variable => variable.Identifier.SpanStart,
            EnumMemberDeclarationSyntax member => member.Identifier.SpanStart,
            _ => node.SpanStart,
        };

    private void CheckReferences(CSharpCompilation compilation, Dictionary<string, bool> context, int[] guards)
    {
        HashSet<int> active = guards.Where(guard => _logic.Evaluate(guard, context)).ToHashSet();
        Dictionary<ISymbol, int> availability = new(SymbolEqualityComparer.Default);
        foreach (SyntaxTree tree in compilation.SyntaxTrees)
        {
            if (!_sources.TryGetValue(tree.FilePath, out SourceConditions? source))
                continue;
            SemanticModel model = compilation.GetSemanticModel(tree);
            foreach (SyntaxNode node in tree.GetRoot().DescendantNodes())
            {
                int guard = source.At(node.SpanStart);
                if (!active.Contains(guard))
                    continue;
                if (node is not (ExpressionSyntax or AttributeSyntax or ConstructorInitializerSyntax))
                    continue;
                SymbolInfo info = model.GetSymbolInfo(node);
                if (info.Symbol is { } symbol)
                    CheckSymbol(node, symbol, guard, availability);
                foreach (ISymbol candidate in info.CandidateSymbols)
                    CheckSymbol(node, candidate, guard, availability);
                if (node is ExpressionSyntax expression)
                {
                    TypeInfo type = model.GetTypeInfo(expression);
                    if (type.Type is { } actual)
                        CheckType(node, actual, guard, availability);
                    if (type.ConvertedType is { } converted)
                        CheckType(node, converted, guard, availability);
                }
            }
        }
        foreach (
            Diagnostic diagnostic in compilation
                .GetDiagnostics()
                .Where(diagnostic => diagnostic.Severity == DiagnosticSeverity.Error)
        )
        {
            if (
                diagnostic.Location.SourceTree is not { } tree
                || !_sources.TryGetValue(tree.FilePath, out SourceConditions? source)
                || active.Contains(source.At(diagnostic.Location.SourceSpan.Start))
            )
                AddFinding("unresolved-compilation", diagnostic.Location, diagnostic.ToString(), context);
        }
    }

    private void CheckType(SyntaxNode node, ITypeSymbol type, int guard, Dictionary<ISymbol, int> availability)
    {
        switch (type)
        {
            case IArrayTypeSymbol array:
                CheckType(node, array.ElementType, guard, availability);
                break;
            case IPointerTypeSymbol pointer:
                CheckType(node, pointer.PointedAtType, guard, availability);
                break;
            case INamedTypeSymbol named:
                CheckSymbol(node, named, guard, availability);
                foreach (ITypeSymbol argument in named.TypeArguments)
                    if (argument is not ITypeParameterSymbol)
                        CheckType(node, argument, guard, availability);
                break;
        }
    }

    private void CheckSymbol(SyntaxNode node, ISymbol symbol, int guard, Dictionary<ISymbol, int> availability)
    {
        if (symbol is IAliasSymbol alias)
            symbol = alias.Target;
        if (symbol is IMethodSymbol { ReducedFrom: { } reduced })
            symbol = reduced;
        // A tuple element name labels a System.ValueTuple field where the tuple type is
        // written; no package declares it, and equal tuple types share the element.
        if (symbol is IFieldSymbol { CorrespondingTupleField: { } element })
            symbol = element;
        symbol = symbol.OriginalDefinition;
        if (
            symbol
            is not (
                INamedTypeSymbol
                or INamespaceSymbol
                or IMethodSymbol
                or IFieldSymbol
                or IPropertySymbol
                or IEventSymbol
                or ILocalSymbol
            )
        )
            return;
        if (!availability.TryGetValue(symbol, out int target))
            availability[symbol] = target = Availability(symbol);
        _references++;
        if (_logic.Counterexample(guard, target) is { } witness)
            AddFinding("package-availability", node.GetLocation(), symbol.ToDisplayString(), witness);
    }

    private int Availability(ISymbol symbol)
    {
        if (IsLocal(symbol))
            return _locals.GetValueOrDefault(LocalKey(symbol), Conditions.False);
        if (_declarations.TryGetValue(Key(symbol), out int known))
            return known;
        if (symbol.DeclaringSyntaxReferences.Length == 0)
            return symbol.ContainingType is { } containing
                ? Availability(containing.OriginalDefinition)
                : Conditions.True;
        int result = Conditions.False;
        foreach (SyntaxReference declaration in symbol.DeclaringSyntaxReferences)
            if (_sources.TryGetValue(declaration.SyntaxTree.FilePath, out SourceConditions? source))
                result = _logic.Or(result, source.At(declaration.Span.Start));
        if (
            result == Conditions.False
            && symbol.ContainingType is { } owner
            && _declarations.TryGetValue(Key(owner), out int generatedOwner)
        )
            return generatedOwner;
        return result;
    }

    private static string Key(ISymbol symbol) =>
        symbol.OriginalDefinition.GetDocumentationCommentId()
        ?? $"{symbol.Kind}:{symbol.OriginalDefinition.ToDisplayString(SymbolDisplayFormat.FullyQualifiedFormat)}";

    private static bool IsLocal(ISymbol symbol) =>
        symbol is ILocalSymbol or IMethodSymbol { MethodKind: MethodKind.LocalFunction };

    private static string LocalKey(ISymbol symbol)
    {
        SyntaxReference declaration = symbol.DeclaringSyntaxReferences.Single();
        SyntaxNode? scope = declaration
            .GetSyntax()
            .AncestorsAndSelf()
            .FirstOrDefault(node =>
                node
                    is BlockSyntax
                        or ForStatementSyntax
                        or CommonForEachStatementSyntax
                        or CatchClauseSyntax
                        or SwitchSectionSyntax
                        or UsingStatementSyntax
            );
        return $"{declaration.SyntaxTree.FilePath}:{scope?.SpanStart}:{symbol.Kind}:{symbol.Name}";
    }

    private void AddFinding(string kind, Location location, string reference, Dictionary<string, bool> witness)
    {
        FileLinePositionSpan span = location.GetLineSpan();
        string key = $"{kind}:{span.Path}:{span.StartLinePosition.Line}:{reference}";
        string[] packages = _input
            .Packages.Where(package => !package.Required && witness.GetValueOrDefault(package.Define))
            .Select(package => package.Id)
            .Order(StringComparer.Ordinal)
            .ToArray();
        HashSet<string> packageDefines = _input.Packages.Select(package => package.Define).ToHashSet();
        string[] defines = witness
            .Where(pair => pair.Value && !packageDefines.Contains(pair.Key))
            .Select(pair => pair.Key)
            .Order(StringComparer.Ordinal)
            .ToArray();
        _findings.TryAdd(key, new(kind, span.Path, span.StartLinePosition.Line + 1, reference, packages, defines));
    }
}
