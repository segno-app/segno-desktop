using Segno.Core;
using Segno.Client;

namespace Segno.Tests;

/// <summary>The shared core through its C# binding: values, errors, callbacks and async calls arrive.</summary>
public sealed class BindingTests
{
    /// <summary>Nothing listens there.</summary>
    private const string Nowhere = "http://127.0.0.1:9";

    private static readonly ThisDevice Device = new("segno-tests", "Segno test", "windows", null, "segno-tests", "Segno tests", "0", false);

    private sealed class Heard : Listener
    {
        public readonly TaskCompletionSource<Connection> Failed = new();

        public void Update(Update update)
        {
            if (update is Segno.Client.Update.Connection { ConnectionValue: Connection.NoAnswer or Connection.ServerError } said)
                Failed.TrySetResult(said.ConnectionValue);
        }
    }

    [Fact]
    public void AnAddressGetsItsForm()
    {
        Assert.Equal("http://music.example:7440", SegnoClientFfiMethods.PlainAddress("music.example:7440", Device));
        Assert.Null(SegnoClientFfiMethods.PlainAddress("not an address", Device));
    }

    [Fact]
    public void TheQueueComesInParts()
    {
        var parts = SegnoClientFfiMethods.QueueParts(["a", "a", "a", null, "b"]);
        Assert.True(parts[0].IsAlbum);
        Assert.Equal((0u, 3u), (parts[0].Start, parts[0].Count));
        Assert.Equal(5, parts.Sum(part => part.Count));
    }

    [Fact]
    public async Task ASignInWithoutAServerIsToldAsThat() =>
        await Assert.ThrowsAsync<SignInException.NoAnswer>(() => SegnoClientFfiMethods.SignIn(Nowhere, "user", "password", Device));

    /// <summary>With the real player, silent: libmpv loads and starts, and the core ends in time.</summary>
    [Fact]
    public async Task TheCoreSaysThatNobodyAnswersAndEnds()
    {
        var folder = Path.Combine(Path.GetTempPath(), $"segno-tests-{Environment.ProcessId}");
        var heard = new Heard();
        try
        {
            using var core = SegnoCore.Start(new Account(Nowhere, "server", "user", folder, Path.Combine(folder, "cache")), "token",
                Device, true, heard);
            Assert.Equal(Connection.NoAnswer, await heard.Failed.Task.WaitAsync(TimeSpan.FromSeconds(30), TestContext.Current.CancellationToken));
            await Assert.ThrowsAsync<ReadException.NoAnswer>(() => core.Search("anything"));
            Assert.True(core.Quit(3000));
        }
        finally
        {
            try
            {
                if (Directory.Exists(folder)) Directory.Delete(folder, recursive: true);
            }
            catch (Exception fault) when (fault is IOException or UnauthorizedAccessException)
            {
                // Windows may still look into it, for viruses.
            }
        }
    }
}
