using Segno.Client;

namespace Segno.Core;

/// <summary>What the views read off the core's records.</summary>
public static class Records
{
    /// <summary>A time on Segno's clock, on this computer's.</summary>
    public static DateTimeOffset? AsTime(this ulong? ms) =>
        ms is { } value ? DateTimeOffset.FromUnixTimeMilliseconds((long)value).ToLocalTime() : null;

    private static readonly System.Collections.Concurrent.ConcurrentDictionary<string, bool> Collages = new();

    /// <summary>Segno made this picture of a playlist from the covers in it: it is transparent between them.</summary>
    public static bool IsCollage(string? coverId) => coverId is not null && Collages.ContainsKey(coverId);

    private static string? First(Credit[] credit) => credit.FirstOrDefault(part => part.ArtistId is not null)?.ArtistId;

    extension(Album album)
    {
        public string? CoverId => album.Cover?.Id;
        public string? ArtistId => First(album.Credit);

        /// <summary>The year of its first release.</summary>
        public int? ReleaseYear => album.OriginalYear ?? album.Year;
    }

    extension(Artist artist)
    {
        public string? CoverId => artist.Cover?.Id;
    }

    extension(Playlist playlist)
    {
        public string? CoverId
        {
            get
            {
                if (playlist.Cover is not { } cover) return null;
                if (cover.Generated) Collages.TryAdd(cover.Id, true);
                return cover.Id;
            }
        }
    }

    extension(Song song)
    {
        public string? CoverId => song.Cover?.Id;
        public string? ArtistId => First(song.Credit);
    }
}
