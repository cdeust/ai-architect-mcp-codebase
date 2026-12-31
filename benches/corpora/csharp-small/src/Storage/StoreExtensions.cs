// Synthetic corpus file: an extension method.
namespace Shop.Storage;

public static class StoreExtensions
{
    public static void Copy<T>(this IStore<T> store, string from, string to)
    {
        store.Set(to, store.Get(from));
    }
}
