using Acacia.Engine;

namespace Acacia.Testing;

public sealed class TestCaseDefinition
{
    public TestCaseDefinition(TestDescriptor descriptor, Func<TestInvocation> create)
    {
        ArgumentNullException.ThrowIfNull(descriptor);
        ArgumentNullException.ThrowIfNull(create);
        ArgumentException.ThrowIfNullOrWhiteSpace(descriptor.Id);
        descriptor.Options.Validate();
        Descriptor = descriptor;
        Create = create;
    }

    public TestDescriptor Descriptor { get; }
    internal Func<TestInvocation> Create { get; }
}
