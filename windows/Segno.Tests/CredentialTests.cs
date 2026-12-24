using Segno.WinUI.Services;

namespace Segno.Tests;

public sealed class CredentialTests
{
    /// <summary>An entry of the test's own.</summary>
    [Fact]
    public void ASecretIsKeptReplacedAndForgotten()
    {
        var name = $"Segno tests {Environment.ProcessId}";
        Assert.Null(CredentialManager.Read(name));
        try
        {
            CredentialManager.Write(name, new("user", "first"));
            CredentialManager.Write(name, new("user", "second ü"));
            Assert.Equal(new("user", "second ü"), CredentialManager.Read(name));
        }
        finally
        {
            CredentialManager.Delete(name);
        }
        Assert.Null(CredentialManager.Read(name));
        Assert.DoesNotContain("second", new CredentialManager.Entry("user", "second").ToString());
    }
}
