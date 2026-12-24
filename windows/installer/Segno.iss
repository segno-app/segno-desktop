; Segno for Windows installer (Inno Setup 6), built by scripts/build-release.ps1.
; Per user, no administrator rights: the app goes to %LOCALAPPDATA%\Programs\Segno with a Start menu shortcut and an
; uninstaller (Settings > Apps). Installing a newer version over an older one upgrades in place (same AppId); an app
; that is running is closed first. One installer per architecture.

#ifndef AppVersion
  #error AppVersion is required
#endif
#ifndef Arch
  #error Arch (arm64 or x64) is required
#endif
#ifndef SourceDir
  #error SourceDir is required
#endif
#ifndef OutputDir
  #define OutputDir "."
#endif

[Setup]
AppId={{A7C4D9E1-52B6-4F38-8E0D-93B1F6C2705A}
AppName=Segno
AppVersion={#AppVersion}
AppVerName=Segno {#AppVersion}
AppPublisher=The Segno Authors
AppCopyright=Copyright 2026 The Segno Authors
AppComments=Music player for Segno
VersionInfoVersion={#AppVersion}
VersionInfoProductName=Segno for Windows
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=
DefaultDirName={autopf}\Segno
DisableProgramGroupPage=yes
; The program folder is emptied at an upgrade and deleted at uninstall, so it is always the app's own: no folder choice.
DisableDirPage=yes
DisableReadyPage=yes
#if Arch == "arm64"
ArchitecturesAllowed=arm64
ArchitecturesInstallIn64BitMode=arm64
#else
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
#endif
MinVersion=10.0.19041
Compression=lzma2/ultra64
SolidCompression=yes
LZMAUseSeparateProcess=yes
OutputDir={#OutputDir}
OutputBaseFilename=segno-windows-{#AppVersion}-{#Arch}-setup
SetupIconFile={#SourceDir}\Assets\Segno.ico
UninstallDisplayIcon={app}\Segno.exe
UninstallDisplayName=Segno
WizardStyle=modern
CloseApplications=yes
RestartApplications=no

[Files]
; The whole published folder. Files of an older version that a newer one no longer has are removed below.
Source: "{#SourceDir}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
; The same shortcut the app writes itself (WindowsShell.EnsureStartShortcut): same name, same AppUserModelID.
Name: "{userprograms}\Segno"; Filename: "{app}\Segno.exe"; Comment: "Plays the music of your Segno server"; AppUserModelID: "Segno.Windows"

[Run]
; Every new file is opened once here, so a virus scan of them happens now and not at the first start (FileWarmup).
Filename: "{app}\Segno.exe"; Parameters: "--prepare"; StatusMsg: "Getting Segno ready for its first start..."; Flags: runhidden
Filename: "{app}\Segno.exe"; Description: "Start Segno"; Flags: nowait postinstall skipifsilent

[UninstallRun]
; A running app of this install quits first (it returns once that one has ended), or its files stay behind.
Filename: "{app}\Segno.exe"; Parameters: "--quit"; Flags: runhidden; RunOnceId: "QuitSegno"

[UninstallDelete]
; Only the program folder: settings and the sign-in (%LOCALAPPDATA%\Segno, Credential Manager) stay.
Type: filesandordirs; Name: "{app}"

[Code]
// An upgrade starts from a clean folder, so files an older version had and this one has not do not linger.
procedure ClearFolder(const Dir: String);
var
  Find: TFindRec;
  Path: String;
begin
  if FindFirst(Dir + '\*', Find) then
  try
    repeat
      if (Find.Name <> '.') and (Find.Name <> '..') then
      begin
        Path := Dir + '\' + Find.Name;
        if (Find.Attributes and FILE_ATTRIBUTE_DIRECTORY) <> 0 then
          DelTree(Path, True, True, True)
        else
          DeleteFile(Path);
      end;
    until not FindNext(Find);
  finally
    FindClose(Find);
  end;
end;

// A running app quits first, with its place told to Segno, also while music plays: closing its window would only
// minimise it then. Returns once it has ended.
function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Code: Integer;
begin
  Result := '';
  if FileExists(ExpandConstant('{app}\Segno.exe')) then
    Exec(ExpandConstant('{app}\Segno.exe'), '--quit', '', SW_HIDE, ewWaitUntilTerminated, Code);
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  if (CurStep = ssInstall) and FileExists(ExpandConstant('{app}\Segno.exe')) then
    ClearFolder(ExpandConstant('{app}'));
end;

// Uninstalling right after the app quit, a file can still be held for a moment (mostly on Windows on ARM with the x64 build),
// and would stay. The program folder is tried again for up to 10 s.
// Settings and the sign-in are not in it.
procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  Dir: String;
  Tries: Integer;
begin
  if CurUninstallStep <> usPostUninstall then Exit;
  SuppressibleMsgBox('Segno is removed. Its settings and the sign-in at Segno stay on this computer for the next install. '
    + 'To end the sign-in, remove this computer from the devices in Segno.', mbInformation, MB_OK, IDOK);
  Dir := ExpandConstant('{app}');
  Tries := 0;
  while DirExists(Dir) and (Tries < 20) do
  begin
    DelTree(Dir, True, True, True);
    if DirExists(Dir) then Sleep(500);
    Tries := Tries + 1;
  end;
end;
