namespace Segno.Core;

/// <summary>Brings a shown list to a new one while keeping its objects, so a list view keeps containers, selection and
/// scroll place.</summary>
public static class ListMerge
{
    /// <summary>
    /// An item of <paramref name="items"/> with the key of a new one (the n-th of that key for the n-th) is kept and takes
    /// over the new one's state. The longest run of kept items already in order stays in place; the rest is removed and
    /// inserted where it now belongs.
    /// </summary>
    public static void Apply<T>(IList<T> items, IReadOnlyList<T> fresh, Func<T, string> key, Action<T, T> update)
        where T : class
    {
        var old = new Dictionary<string, Queue<int>>();
        for (var i = 0; i < items.Count; i++)
        {
            var k = key(items[i]);
            if (!old.TryGetValue(k, out var places)) old[k] = places = new Queue<int>();
            places.Enqueue(i);
        }
        // Of equal items that became more or fewer nobody can say which is which: none is kept, so a selection does not
        // pass on to another one.
        var count = fresh.CountBy(key).ToDictionary();
        foreach (var (k, places) in old)
            if (count.GetValueOrDefault(k) != places.Count && (places.Count > 1 || count.GetValueOrDefault(k) > 1)) places.Clear();
        var target = new T[fresh.Count];
        var from = new int[fresh.Count];
        for (var j = 0; j < fresh.Count; j++)
        {
            if (old.TryGetValue(key(fresh[j]), out var places) && places.TryDequeue(out var i))
            {
                target[j] = items[i];
                from[j] = i;
                update(items[i], fresh[j]);
            }
            else
            {
                target[j] = fresh[j];
                from[j] = -1;
            }
        }
        var stay = LongestRising(from);
        for (var i = items.Count - 1; i >= 0; i--)
            if (!stay.Contains(i)) items.RemoveAt(i);
        for (var j = 0; j < target.Length; j++)
            if (j >= items.Count || !ReferenceEquals(items[j], target[j])) items.Insert(j, target[j]);
    }

    /// <summary>The members of the longest rising subsequence of the non-negative values.</summary>
    private static HashSet<int> LongestRising(int[] values)
    {
        // ends[n]: where the lowest last value of a rising run of n + 1 is.
        var ends = new List<int>();
        var before = new int[values.Length];
        for (var j = 0; j < values.Length; j++)
        {
            if (values[j] < 0) continue;
            int low = 0, high = ends.Count;
            while (low < high)
            {
                var mid = (low + high) / 2;
                if (values[ends[mid]] < values[j]) low = mid + 1;
                else high = mid;
            }
            before[j] = low > 0 ? ends[low - 1] : -1;
            if (low == ends.Count) ends.Add(j);
            else ends[low] = j;
        }
        var members = new HashSet<int>();
        for (var j = ends.Count > 0 ? ends[^1] : -1; j >= 0; j = before[j]) members.Add(values[j]);
        return members;
    }
}
