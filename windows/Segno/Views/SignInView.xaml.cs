using System.ComponentModel;
using Segno.Core;
using Segno.Client;
using Segno.WinUI.Controls;
using Segno.WinUI.Services;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;

namespace Segno.WinUI.Views;

/// <summary>
/// Sign in: server, user name and password for a device token. The password goes to Segno once and
/// is kept nowhere; the token goes to Windows Credential Manager.
/// </summary>
public sealed partial class SignInView : UserControl
{
    /// <summary>What a development build says to any other server (REQ-QLT-05).</summary>
    public const string TestServersOnly = "A development build signs in to test servers only.";

    private const string NotAnAddress = "This is not a server address. Example: https://music.example:7440";

    private readonly Action<SignedIn, string> _signedIn;

    private readonly Action? _cancelled;

    /// <summary>Only a test run's sign-in can end with the app.</summary>
    private bool _keep = true;

    /// <summary><paramref name="message"/>: why the person is here. <paramref name="cancelled"/>: a sign-in is still
    /// there to go back to ("Edit sign-in…").</summary>
    public SignInView(Action<SignedIn, string> signedIn, string? server = null, string? userName = null,
        string? message = null, Action? cancelled = null)
    {
        _signedIn = signedIn;
        InitializeComponent();
        Server.Text = server ?? "";
        UserName.Text = userName ?? "";
        _cancelled = cancelled;
        if (message is not null) ShowError(CredentialsError, message);
        if (cancelled is not null) CancelButton.Visibility = Visibility.Visible;
        Loaded += (_, _) => (Server.Text.Length == 0 ? Server : UserName.Text.Length == 0 ? UserName : (Control)Password).Focus(FocusState.Programmatic);
    }

    private void OnInputChanged(object sender, TextChangedEventArgs e) => UpdateButton();

    private void OnPasswordChanged(object sender, RoutedEventArgs e) => UpdateButton();

    private void UpdateButton() => SignInButton.IsEnabled =
        Server.Text.Trim().Length > 0 && UserName.Text.Trim().Length > 0 && Password.Password.Length > 0 && !Busy.IsActive;

    private void OnPasswordKeyDown(object sender, KeyRoutedEventArgs e)
    {
        if (e.Key == Windows.System.VirtualKey.Enter && SignInButton.IsEnabled) OnSignIn(sender, e);
    }

    private async void OnSignIn(object sender, RoutedEventArgs e)
    {
        ServerError.Visibility = CredentialsError.Visibility = Visibility.Collapsed;
        var device = ThisComputer.Device;
        if (SegnoClientFfiMethods.PlainAddress(Server.Text.Trim(), device) is not { } address)
        {
            ShowError(ServerError, NotAnAddress);
            return;
        }
        if (!AppPaths.MaySignIn(address))
        {
            ShowError(ServerError, TestServersOnly);
            return;
        }
        SetBusy(true);
        var leaving = false;
        try
        {
            var session = await SegnoClientFfiMethods.SignIn(address, UserName.Text.Trim(), Password.Password, device);
            Password.Password = "";
            var account = SignedIn.From(session);
            try
            {
                SignInStore.Save(account, session.Token, _keep);
            }
            catch (Win32Exception error)
            {
                Log.Failed("keeping the sign-in", error);
                await SegnoClientFfiMethods.SignOut(address, session.Token, device);
                ShowError(CredentialsError, "Windows did not keep the sign-in. Try again.");
                return;
            }
            leaving = true;
            _signedIn(account, session.Token);
        }
        catch (SignInException error)
        {
            switch (error)
            {
                case SignInException.Credentials: ShowError(CredentialsError, "The user name or password is wrong."); break;
                case SignInException.TooManyAttempts: ShowError(CredentialsError, "Too many attempts. Try again in a few minutes."); break;
                case SignInException.Address: ShowError(ServerError, NotAnAddress); break;
                case SignInException.NotSegno: ShowError(ServerError, "There is no Segno server at this address."); break;
                case SignInException.AppTooOld: ShowError(CredentialsError, Words.Of(Versions.AppTooOld)!); break;
                case SignInException.ServerTooOld: ShowError(CredentialsError, Words.Of(Versions.ServerTooOld)!); break;
                default: ShowError(ServerError, "No Segno server answers at this address."); break;
            }
        }
        finally
        {
            // Signed in: the form stays busy until the new window or the library takes its place.
            if (!leaving) SetBusy(false);
        }
    }

    /// <summary>A test run signs in by itself (development builds, SEGNO_APP_SIGN_IN = user:password@address).</summary>
    public void SignInForTest(string text, bool keep)
    {
        var (at, colon) = (text.LastIndexOf('@'), text.IndexOf(':'));
        if (colon < 0 || at < colon) return;
        UserName.Text = text[..colon];
        Password.Password = text[(colon + 1)..at];
        Server.Text = text[(at + 1)..];
        _keep = keep;
        OnSignIn(this, new RoutedEventArgs());
    }

    private void OnCancel(object sender, RoutedEventArgs e) => _cancelled?.Invoke();

    private void SetBusy(bool busy)
    {
        Busy.IsActive = busy;
        Busy.Visibility = busy ? Visibility.Visible : Visibility.Collapsed;
        SignInLabel.Opacity = busy ? 0 : 1;
        CancelButton.IsEnabled = !busy;
        UpdateButton();
    }

    private static void ShowError(TextBlock line, string text)
    {
        line.Text = text;
        line.Visibility = Visibility.Visible;
        LiveText.Announce(line);
    }
}
