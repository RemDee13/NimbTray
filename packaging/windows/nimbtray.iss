; The installer for Windows. `cargo xtask installer` runs Inno Setup 6.7 or newer on it.
; It installs for the current user only, so Windows asks for no administrator rights.

#ifndef Version
  #error Start it with `cargo xtask installer`, which passes the version and the folders.
#endif

[Setup]
; Windows and later versions find an installed copy by this value. It must never change.
AppId={{F6EFE258-3B12-4E30-AF13-D189EC30CA89}
AppName=NimbTray
AppVersion={#Version}
AppVerName=NimbTray {#Version}
AppPublisher=RemDee13
AppPublisherURL=https://github.com/RemDee13/NimbTray
AppSupportURL=https://github.com/RemDee13/NimbTray/issues
AppUpdatesURL=https://github.com/RemDee13/NimbTray/releases
VersionInfoVersion={#Version}
PrivilegesRequired=lowest
; Windows 10 22H2, see "Supported systems" in docs/stack.md.
MinVersion=10.0.19045
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
DefaultDirName={autopf}\NimbTray
DisableDirPage=auto
DisableProgramGroupPage=yes
DisableReadyPage=yes
; A running NimbTray keeps its file busy. Setup closes it, also during a silent update.
CloseApplications=force
RestartApplications=no
OutputDir={#Output}
OutputBaseFilename={#Name}
; Virus scanners flag the 32-bit start of Inno Setup, whatever is packed. These two lines had the
; fewest false alarms, see "The installer starts in 64 bits" in docs/decision-log.md.
UseSetupLdr=x64
Compression=lzma2/normal
SolidCompression=yes
WizardStyle=modern dynamic
SetupIconFile=..\..\assets\icon\nimbtray.ico
WizardSmallImageFile=..\..\assets\icon\nimbtray.png
UninstallDisplayIcon={app}\NimbTray.exe
UninstallDisplayName=NimbTray

[Languages]
Name: "en"; MessagesFile: "compiler:Default.isl"
Name: "ru"; MessagesFile: "compiler:Languages\Russian.isl"

[CustomMessages]
en.DeleteData=Delete your NimbTray settings, clipboard history, shelf and notes as well?%n%nThis cannot be undone. Choose No to keep them for a later installation.
ru.DeleteData=Удалить также настройки NimbTray, историю буфера, полку и заметки?%n%nОтменить это нельзя. Выберите «Нет», чтобы сохранить их для следующей установки.

[Files]
Source: "{#Source}\*"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\NimbTray"; Filename: "{app}\NimbTray.exe"

[Registry]
; Written by the switch in the settings of NimbTray, never by this installer.
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: none; ValueName: "NimbTray"; Flags: uninsdeletevalue

[Run]
Filename: "{app}\NimbTray.exe"; Description: "{cm:LaunchProgram,NimbTray}"; Flags: nowait postinstall skipifsilent

[InstallDelete]
; An update from inside the program may have left the version before it there.
Type: filesandordirs; Name: "{app}\.NimbTray-update"

[UninstallDelete]
Type: filesandordirs; Name: "{app}\.NimbTray-update"

[UninstallRun]
; Otherwise the file of a running NimbTray stays behind.
Filename: "{sys}\taskkill.exe"; Parameters: "/F /IM NimbTray.exe"; Flags: runhidden; RunOnceId: "StopNimbTray"

[Code]
{ Deleting is never the default, and a silent uninstall keeps everything. }
procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  Settings, Contents: String;
begin
  if CurUninstallStep <> usPostUninstall then
    Exit;
  Settings := ExpandConstant('{userappdata}\NimbTray');
  Contents := ExpandConstant('{localappdata}\NimbTray');
  if not (DirExists(Settings) or DirExists(Contents)) then
    Exit;
  if SuppressibleMsgBox(CustomMessage('DeleteData'), mbConfirmation, MB_YESNO or MB_DEFBUTTON2, IDNO) = IDYES then
  begin
    DelTree(Settings, True, True, True);
    DelTree(Contents, True, True, True);
  end;
end;
