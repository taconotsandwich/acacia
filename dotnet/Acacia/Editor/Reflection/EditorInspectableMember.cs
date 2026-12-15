using System.Reflection;
using Acacia.Engine;

namespace Acacia.Editor.Reflection;

public sealed record EditorInspectableMember(
    MemberInfo Member,
    EditorMemberKind Kind,
    PropertyPath Path,
    string DisplayName,
    Type ValueType,
    bool IsReadOnly
);
