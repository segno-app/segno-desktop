using System.Globalization;
using Segno.Client;

namespace Segno.Core;

/// <summary>The core's notices, failures and headings in words.</summary>
public static class Words
{
    private const string Gone = "It has been removed from the library.";
    private const string NotUnderstood = "Segno gave an answer that the app does not understand.";
    private const string NoAnswer = "Segno did not answer.";

    public static string Of(Notice notice) => notice switch
    {
        Notice.DidNotRespond said => $"“{said.Device}” did not respond",
        Notice.CouldNot { Reason: "song_unavailable" } said => $"“{said.Device}” could not play this song",
        Notice.CouldNot { Reason: "offline" or "device_offline" or "no_answer" } said => $"“{said.Device}” is offline",
        Notice.CouldNot said => $"“{said.Device}” could not do that",
        Notice.SegnoDidNotAnswer => "Segno did not answer",
        Notice.Refused refused => Of(refused.Why),
        Notice.QueueChanged => "The queue changed meanwhile, so nothing was done",
        Notice.NothingToPlay => "None of these songs is in the library any more",
        Notice.DidNotStart => "The song did not start",
        Notice.BrokeOff => "The connection broke off, so the music is paused",
        Notice.Unplayable => "This song cannot be played",
        Notice.Skipped said => $"“{said.Title}” cannot be played, so it was skipped",
        Notice.NoOutput => "There is no sound output, so the music is paused",
        Notice.NotRated => "The rating could not be saved",
        Notice.NotAdded { Why: AddFailure.Gone } => Gone,
        Notice.NotAdded { Why: AddFailure.Failed } => NotUnderstood,
        Notice.NotAdded { Why: AddFailure.Empty } => "There are no songs in it.",
        Notice.NotAdded => NoAnswer,
        _ => "Something went wrong in the app. The details are in its log",
    };

    private static string Of(Refusal refusal) => refusal switch
    {
        Refusal.EmptyQueue => "There is nothing to play",
        Refusal.EndOfQueue => "This is the last song of the queue",
        Refusal.NothingToPlay => "The DJ found nothing to play",
        Refusal.NoPlayer => "No device can play now",
        Refusal.DeviceOffline => "This device is offline",
        Refusal.SingleRelease => "There is only one album by this artist",
        Refusal.NotFound => "It is no longer in the library",
        Refusal.QueueChanged => "The queue changed meanwhile",
        Refusal.NotReady => "Segno is not ready yet",
        _ => "Segno refused this",
    };

    /// <summary>The connection was there and is gone.</summary>
    public const string ConnectionLost = "The connection to Segno was lost. The app keeps trying.";

    /// <summary>Why there has been no connection yet.</summary>
    public static string Unreachable(Connection connection, Versions versions) => connection switch
    {
        Connection.WrongVersion when Of(versions) is { } tooOld => tooOld,
        Connection.WrongVersion or Connection.ServerError => "Segno answers with an error. The app keeps trying by itself.",
        _ => "Segno is not answering. The app keeps trying by itself.",
    };

    /// <summary>Which of the two needs an update; null when they fit.</summary>
    public static string? Of(Versions versions) => versions switch
    {
        Versions.AppTooOld => "This app is too old for your Segno server. Update this app.",
        Versions.ServerTooOld => "Your Segno server is too old for this app. Update Segno on your server.",
        _ => null,
    };

    public static string Of(Exception error) => error switch
    {
        ReadException.Gone => Gone,
        ReadException.Failed => NotUnderstood,
        _ => NoAnswer,
    };

    public static string Of(Heading heading) => heading switch
    {
        Heading.Letter letter => letter.LetterValue,
        Heading.Year { YearValue: { } year } => year.ToString(CultureInfo.InvariantCulture),
        Heading.Year => "Undated",
        Heading.Today => "Today",
        Heading.Yesterday => "Yesterday",
        Heading.ThisWeek => "This week",
        Heading.EarlierInMonth month => $"Earlier in {CultureInfo.InvariantCulture.DateTimeFormat.GetMonthName(month.Number)}",
        Heading.Month month => CultureInfo.InvariantCulture.DateTimeFormat.GetMonthName(month.Number),
        Heading.UnknownDate => "Unknown date",
        _ => "",
    };
}
