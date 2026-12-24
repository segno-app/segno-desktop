using System.ComponentModel;
using System.Runtime.InteropServices;

namespace Segno.WinUI.Services;

/// <summary>
/// Generic credentials of Windows Credential Manager that stay on this computer (CRED_PERSIST_LOCAL_MACHINE): a device
/// token belongs to one install and must not roam to another PC. Failures throw <see cref="Win32Exception"/>, whose
/// text never holds the secret.
/// </summary>
internal static class CredentialManager
{
    public sealed record Entry(string UserName, string Secret)
    {
        public override string ToString() => $"Entry {{ UserName = {UserName} }}";
    }

    /// <summary>The entry named <paramref name="target"/>, or null when there is none.</summary>
    public static Entry? Read(string target)
    {
        if (!CredRead(target, TypeGeneric, 0, out var pointer))
        {
            var error = Marshal.GetLastPInvokeError();
            return error == ErrorNotFound ? null : throw new Win32Exception(error);
        }
        try
        {
            var credential = Marshal.PtrToStructure<Credential>(pointer);
            var secret = credential.BlobSize == 0 ? "" : Marshal.PtrToStringUni(credential.Blob, (int)credential.BlobSize / 2);
            return new Entry(Marshal.PtrToStringUni(credential.UserName) ?? "", secret);
        }
        finally
        {
            CredFree(pointer);
        }
    }

    public static void Write(string target, Entry entry)
    {
        var credential = new Credential
        {
            Type = TypeGeneric,
            TargetName = Marshal.StringToHGlobalUni(target),
            UserName = Marshal.StringToHGlobalUni(entry.UserName),
            Blob = Marshal.StringToHGlobalUni(entry.Secret),
            BlobSize = (uint)entry.Secret.Length * 2,
            Persist = PersistLocalMachine,
        };
        try
        {
            if (!CredWrite(ref credential, 0)) throw new Win32Exception(Marshal.GetLastPInvokeError());
        }
        finally
        {
            Marshal.FreeHGlobal(credential.TargetName);
            Marshal.FreeHGlobal(credential.UserName);
            Marshal.ZeroFreeGlobalAllocUnicode(credential.Blob);
        }
    }

    /// <summary>Removes the entry; none there is fine.</summary>
    public static void Delete(string target)
    {
        if (CredDelete(target, TypeGeneric, 0)) return;
        var error = Marshal.GetLastPInvokeError();
        if (error != ErrorNotFound) throw new Win32Exception(error);
    }

    private const uint TypeGeneric = 1;
    private const uint PersistLocalMachine = 2;
    private const int ErrorNotFound = 1168;

    [StructLayout(LayoutKind.Sequential)]
    private struct Credential
    {
        public uint Flags;
        public uint Type;
        public IntPtr TargetName;
        public IntPtr Comment;
        public long LastWritten;
        public uint BlobSize;
        public IntPtr Blob;
        public uint Persist;
        public uint AttributeCount;
        public IntPtr Attributes;
        public IntPtr TargetAlias;
        public IntPtr UserName;
    }

    [DllImport("advapi32.dll", EntryPoint = "CredReadW", CharSet = CharSet.Unicode, SetLastError = true)]
    private static extern bool CredRead(string target, uint type, uint flags, out IntPtr credential);

    [DllImport("advapi32.dll", EntryPoint = "CredWriteW", SetLastError = true)]
    private static extern bool CredWrite(ref Credential credential, uint flags);

    [DllImport("advapi32.dll", EntryPoint = "CredDeleteW", CharSet = CharSet.Unicode, SetLastError = true)]
    private static extern bool CredDelete(string target, uint type, uint flags);

    [DllImport("advapi32.dll")]
    private static extern void CredFree(IntPtr buffer);
}
