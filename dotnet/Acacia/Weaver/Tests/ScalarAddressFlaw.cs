namespace Acacia.Weaver.Tests;

public enum ScalarAddressFlaw
{
    None,
    RefLocal,
    RefReturn,
    RefCall,
    Interlocked,
    Branch,
    MultiAliasWrite,
    GenericOverload,
}
