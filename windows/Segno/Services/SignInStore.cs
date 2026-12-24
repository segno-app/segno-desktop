using System.ComponentModel;
using System.Text.Json;
using Segno.Core;
using Segno.Client;

namespace Segno.WinUI.Services;

/// <summary>Who is signed in where: everything of a sign-in but the token.</summary>
public sealed record SignedIn(string Address, string ServerId, string ServerName, string UserId, string UserName, string DeviceId)
{
    public static SignedIn From(Session session) => new(session.Address, session.ServerId, session.ServerName, session.UserId,
        session.UserName, session.DeviceId);

    /// <summary>"music.example:7440".</summary>
    public string Host => new Uri(Address).Authority;
}

/// <summary>
/// The sign-in between two starts: the token in Windows Credential Manager on this computer only, the rest in the
/// settings. The password is kept nowhere, and the token is never logged.
/// </summary>
public static class SignInStore
{
    private const string AccountKey = "account";

    /// <summary>Null when nobody is signed in.</summary>
    public static (SignedIn Account, string Token)? Load()
    {
        if (LocalSettings.Get(AccountKey) is not { Length: > 0 } text) return null;
        try
        {
            if (JsonSerializer.Deserialize(text, StoredJson.Default.SignedIn) is { } account && CredentialManager.Read(AppPaths.CredentialName) is { } entry
                && entry.UserName == Owner(account)) return (account, entry.Secret);
        }
        catch (Exception error) when (error is Win32Exception or JsonException)
        {
            Log.Failed("reading the sign-in", error);
        }
        return null;
    }

    /// <summary>What the sign-in page starts with.</summary>
    public static (string? Address, string? UserName) Last => (LocalSettings.Get("last-address"), LocalSettings.Get("last-user"));

    /// <exception cref="Win32Exception">Windows did not keep the token.</exception>
    public static void Save(SignedIn account, string token, bool keep)
    {
        if (keep) CredentialManager.Write(AppPaths.CredentialName, new CredentialManager.Entry(Owner(account), token));
        else Clear();
        LocalSettings.Set("last-address", account.Address);
        LocalSettings.Set("last-user", account.UserName);
        if (keep) LocalSettings.Set(AccountKey, JsonSerializer.Serialize(account, StoredJson.Default.SignedIn));
    }

    public static void Clear()
    {
        LocalSettings.Set(AccountKey, "");
        try
        {
            CredentialManager.Delete(AppPaths.CredentialName);
        }
        catch (Win32Exception error)
        {
            Log.Failed("removing the sign-in", error);
        }
    }

    /// <summary>Which account the token belongs to, so that it never goes to another server.</summary>
    private static string Owner(SignedIn account) => $"{account.Address}|{account.UserName}";
}
