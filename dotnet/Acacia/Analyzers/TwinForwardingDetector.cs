using System;
using System.Collections.Generic;
using System.Linq;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp.Syntax;

namespace Acacia.Analyzers
{
    internal static class TwinForwardingDetector
    {
        /// Returns true if a C# method overload's body only calls a same-named
        /// public overload on the same type, filling defaults or unpacking a struct
        /// parameter (for example `Raycast(Ray, ..)` calling
        /// `Raycast(ray.Origin, ray.Direction, ..)`). One that calls a non-public
        /// overload is the only public form of it.
        public static bool IsForwardingOverload(IMethodSymbol method, Compilation compilation)
        {
            if (method.DeclaringSyntaxReferences.Length != 1)
            {
                return false;
            }

            SyntaxNode syntax = method.DeclaringSyntaxReferences[0].GetSyntax();
            if (!(syntax is MethodDeclarationSyntax methodDecl))
            {
                return false;
            }

            ExpressionSyntax? callExpr = ExtractSingleBodyExpression(methodDecl);
            if (!(callExpr is InvocationExpressionSyntax invocation))
            {
                return false;
            }

            SemanticModel model = compilation.GetSemanticModel(syntax.SyntaxTree);
            SymbolInfo targetInfo = model.GetSymbolInfo(invocation);
            if (!(targetInfo.Symbol is IMethodSymbol target) || target.DeclaredAccessibility != Accessibility.Public)
            {
                return false;
            }

            if (SymbolEqualityComparer.Default.Equals(target.OriginalDefinition, method.OriginalDefinition))
            {
                return false;
            }

            if (
                !string.Equals(target.Name, method.Name, StringComparison.Ordinal)
                || !SymbolEqualityComparer.Default.Equals(target.ContainingType, method.ContainingType)
            )
            {
                return false;
            }

            var paramNames = new HashSet<string>(method.Parameters.Select(p => p.Name), StringComparer.Ordinal);

            foreach (ArgumentSyntax arg in invocation.ArgumentList.Arguments)
            {
                if (!IsDefaultOrUnpackedArgument(arg.Expression, paramNames, model))
                {
                    return false;
                }
            }

            return true;
        }

        /// Returns true if a constructor only chains `: this(...)` to a public
        /// constructor with default values or unpacked parameter fields. One that
        /// chains to a non-public constructor is the only public form of it.
        public static bool IsForwardingConstructor(IMethodSymbol ctor, Compilation compilation)
        {
            if (ctor.DeclaringSyntaxReferences.Length != 1)
            {
                return false;
            }

            SyntaxNode syntax = ctor.DeclaringSyntaxReferences[0].GetSyntax();
            if (!(syntax is ConstructorDeclarationSyntax ctorDecl))
            {
                return false;
            }

            if (
                ctorDecl.Initializer == null
                || !ctorDecl.Initializer.ThisOrBaseKeyword.IsKind(Microsoft.CodeAnalysis.CSharp.SyntaxKind.ThisKeyword)
            )
            {
                return false;
            }

            bool emptyBody =
                (ctorDecl.Body != null && ctorDecl.Body.Statements.Count == 0) && ctorDecl.ExpressionBody == null;
            if (!emptyBody)
            {
                return false;
            }

            SemanticModel model = compilation.GetSemanticModel(syntax.SyntaxTree);
            if (
                !(model.GetSymbolInfo(ctorDecl.Initializer).Symbol is IMethodSymbol target)
                || target.DeclaredAccessibility != Accessibility.Public
            )
            {
                return false;
            }

            var paramNames = new HashSet<string>(ctor.Parameters.Select(p => p.Name), StringComparer.Ordinal);

            foreach (ArgumentSyntax arg in ctorDecl.Initializer.ArgumentList.Arguments)
            {
                if (!IsDefaultOrUnpackedArgument(arg.Expression, paramNames, model))
                {
                    return false;
                }
            }

            return true;
        }

        private static ExpressionSyntax? ExtractSingleBodyExpression(MethodDeclarationSyntax decl)
        {
            if (decl.ExpressionBody != null)
            {
                return decl.ExpressionBody.Expression;
            }

            if (decl.Body == null || decl.Body.Statements.Count != 1)
            {
                return null;
            }

            StatementSyntax stmt = decl.Body.Statements[0];
            if (stmt is ReturnStatementSyntax ret)
            {
                return ret.Expression;
            }

            if (stmt is ExpressionStatementSyntax exprStmt)
            {
                return exprStmt.Expression;
            }

            return null;
        }

        private static bool IsDefaultOrUnpackedArgument(
            ExpressionSyntax expr,
            HashSet<string> paramNames,
            SemanticModel model
        )
        {
            while (expr is ParenthesizedExpressionSyntax paren)
            {
                expr = paren.Expression;
            }

            if (expr is CastExpressionSyntax cast)
            {
                expr = cast.Expression;
            }

            // Direct parameter passthrough: `x`
            if (expr is IdentifierNameSyntax ident)
            {
                if (paramNames.Contains(ident.Identifier.ValueText))
                {
                    return true;
                }

                ISymbol? sym = model.GetSymbolInfo(ident).Symbol;
                return sym is IFieldSymbol field && (field.IsConst || field.IsStatic)
                    || sym is IPropertySymbol prop && prop.IsStatic;
            }

            // Literals and `default` / `default(T)` / `new T()` / `null`
            if (
                expr is LiteralExpressionSyntax
                || expr is DefaultExpressionSyntax
                || expr is PrefixUnaryExpressionSyntax { Operand: LiteralExpressionSyntax }
                || expr is ObjectCreationExpressionSyntax { ArgumentList: null }
                || expr is ObjectCreationExpressionSyntax { ArgumentList: { Arguments: { Count: 0 } } }
                || expr is ImplicitObjectCreationExpressionSyntax { ArgumentList: { Arguments: { Count: 0 } } }
            )
            {
                return true;
            }

            // Member access on a parameter (`ray.Origin`, `plane.Normal`) or static default (`Filter.Default`)
            if (expr is MemberAccessExpressionSyntax memberAccess)
            {
                if (IsParameterRootedChain(memberAccess, paramNames))
                {
                    return true;
                }

                ISymbol? sym = model.GetSymbolInfo(memberAccess).Symbol;
                if (sym is IFieldSymbol field && (field.IsConst || field.IsStatic))
                {
                    return true;
                }

                if (sym is IPropertySymbol prop && prop.IsStatic)
                {
                    return true;
                }
            }

            // Constant expressions (e.g. `-1`, `0u`, `float.PositiveInfinity`)
            if (model.GetConstantValue(expr).HasValue)
            {
                return true;
            }

            return false;
        }

        private static bool IsParameterRootedChain(MemberAccessExpressionSyntax access, HashSet<string> paramNames)
        {
            ExpressionSyntax current = access.Expression;
            while (current is MemberAccessExpressionSyntax inner)
            {
                current = inner.Expression;
            }

            return current is IdentifierNameSyntax ident && paramNames.Contains(ident.Identifier.ValueText);
        }
    }
}
