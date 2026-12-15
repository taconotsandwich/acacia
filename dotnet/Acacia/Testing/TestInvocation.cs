using Acacia.Engine;

namespace Acacia.Testing;

public sealed record TestInvocation(
    Func<TestContext, Task> Body,
    Func<TestContext, Task>[] BeforeEach,
    Func<TestContext, Task>[] AfterEach
);
