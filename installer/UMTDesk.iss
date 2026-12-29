; Builds dist\UMTDesk-Setup.exe. First: cargo build --release --target <each target below>
#define X64 "..\target\x86_64-pc-windows-msvc\release\umtdesk.exe"
#define X86 "..\target\i686-pc-windows-msvc\release\umtdesk.exe"
#define RunKey "Software\Microsoft\Windows\CurrentVersion\Run"

[Setup]
; Never change the id: updates and uninstalling find the program by it.
AppId={{6B1E6C0E-8C1D-4B7B-9B1C-5D2B6F0A7E31}
AppName=UMTDesk
AppVersion={#GetVersionNumbersString(X64)}
AppPublisher=umutlab
AppPublisherURL=https://github.com/umutlab/UMTDesk
VersionInfoVersion={#GetVersionNumbersString(X64)}
; For the current user only, so no administrator rights are needed.
PrivilegesRequired=lowest
DefaultDirName={autopf}\UMTDesk
DisableProgramGroupPage=yes
MinVersion=10.0
ArchitecturesInstallIn64BitMode=x64compatible
UninstallDisplayIcon={app}\UMTDesk.exe
SetupIconFile=..\assets\icon.ico
WizardStyle=modern
LicenseFile=..\LICENSE
Compression=lzma2/max
SolidCompression=yes
OutputDir=..\dist
OutputBaseFilename=UMTDesk-Setup

[Languages]
Name: "en"; MessagesFile: "compiler:Default.isl"
Name: "tr"; MessagesFile: "compiler:Languages\Turkish.isl"

[CustomMessages]
en.DeleteData=Also delete your UMTDesk settings, imported cursors and downloaded wallpapers?
tr.DeleteData=UMTDesk ayarların, eklediğin imleçler ve indirdiğin duvar kâğıtları da silinsin mi?

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; Flags: unchecked

[Files]
; The 32-bit one comes first: ExtractTemporaryFile below takes it, and it runs everywhere.
Source: "{#X86}"; DestDir: "{app}"; DestName: "UMTDesk.exe"; Check: not Is64BitInstallMode; Flags: ignoreversion
Source: "{#X64}"; DestDir: "{app}"; DestName: "UMTDesk.exe"; Check: Is64BitInstallMode; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\UMTDesk"; Filename: "{app}\UMTDesk.exe"
Name: "{autodesktop}\UMTDesk"; Filename: "{app}\UMTDesk.exe"; Tasks: desktopicon

[Registry]
; "Start with Windows" may still point to a copy that was used without installing.
Root: HKCU; Subkey: "{#RunKey}"; ValueType: string; ValueName: "UMTDesk"; ValueData: """{app}\UMTDesk.exe"" --engine"; Check: HasAutostart

[Run]
Filename: "{app}\UMTDesk.exe"; Description: "{cm:LaunchProgram,UMTDesk}"; Flags: nowait postinstall skipifsilent
Filename: "{app}\UMTDesk.exe"; Parameters: "--engine"; Flags: nowait skipifnotsilent; Check: HasAutostart

[UninstallRun]
; Closes the program, gives the old cursors back and removes "start with Windows".
Filename: "{app}\UMTDesk.exe"; Parameters: "--uninstall"; RunOnceId: "restore"

[Code]
function HasAutostart: Boolean;
begin
  Result := RegValueExists(HKCU, '{#RunKey}', 'UMTDesk');
end;

{ The new exe closes a running copy, wherever that one was started from. }
function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Code: Integer;
begin
  ExtractTemporaryFile('UMTDesk.exe');
  Exec(ExpandConstant('{tmp}\UMTDesk.exe'), '--quit', '', SW_HIDE, ewWaitUntilTerminated, Code);
  Result := '';
end;

procedure CurUninstallStepChanged(Step: TUninstallStep);
begin
  if (Step = usPostUninstall) and not UninstallSilent
    and (MsgBox(CustomMessage('DeleteData'), mbConfirmation, MB_YESNO or MB_DEFBUTTON2) = IDYES) then
    DelTree(ExpandConstant('{userappdata}\UMTDesk'), True, True, True);
end;
