// Synthetic corpus file: a generic interface, and the first part of a partial type.
using System.Collections.Generic;

namespace Shop.Storage
{
    public interface IStore<T>
    {
        T Get(string key);
        void Set(string key, T value);
    }

    public partial class MemoryStore<T> : IStore<T>
    {
        private readonly Dictionary<string, T> _data = new();
        private readonly ILogger _logger;

        public MemoryStore(ILogger logger)
        {
            _logger = logger;
        }

        public int Count => _data.Count;

        public T Get(string key)
        {
            Trace("get", key);
            return _data[key];
        }

        public void Set(string key, T value)
        {
            Trace("set", key);
            _data[key] = value;
        }
    }
}
