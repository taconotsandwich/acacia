using Acacia.Engine;

namespace Acacia.Weaver.TestFixtures;

public abstract class AggregateAliasReturnScript : AcaciaScript
{
    [NonSerialized]
    private AggregateRoot Settings = new();

    public void MutateItemsView() => Settings.ItemsView!.Add("lost");

    public void MutateChildView() => Settings.ChildView!.Set(1);

    public void MutateRef() => Settings.RefNumber++;

    public void MutateItemsMethod() => Settings.GetItems()!.Add("lost");

    public void MutateChildMethod() => Settings.GetChild()!.Set(1);

    public void MutateObjectCast() => ((List<string>)Settings.GetObject()).Add("lost");

    public void MutateInterface() => Settings.ItemsViewAsIList.Add("lost");

    public void MutateBase() => Settings.GetBaseView().Mutate(1);

    public void MutateWrapper() => Settings.GetWrapper().Items.Add("lost");

    public void MutateNullableWrapper() =>
        Settings.GetNullableWrapper()!.Value.Items.Add("lost");

    public void MutateGenericWrapper() => Settings.GetGenericWrapper().Value.Add("lost");

    public void MutateGenericMethodWrapper() =>
        Settings.GetGenericWrapper<AggregateAliasWrapper>().Items.Add("lost");

    public void MutateNullableGenericMethodWrapper() =>
        Settings.GetNullableGenericWrapper<AggregateAliasWrapper>()!.Value.Items.Add("lost");
}
