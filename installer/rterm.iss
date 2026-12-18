; Inno Setup script for rterm. Build with build-installer.ps1 (it passes AppVersion).

#ifndef AppVersion
  #define AppVersion "0.1.0"
#endif

[Setup]
; Keep this AppId the same across versions so upgrades replace the old install.
AppId={{718DF3D9-EB46-484A-BC64-2E69817F70D5}
AppName=rterm
AppVersion={#AppVersion}
AppVerName=rterm {#AppVersion}
AppPublisher=rterm
DefaultDirName={autopf}\rterm
DefaultGroupName=rterm
DisableProgramGroupPage=yes
; Per-user install by default (no admin prompt); the user can choose "all users" instead.
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.17763
WizardStyle=modern
SetupIconFile=..\assets\icon.ico
UninstallDisplayIcon={app}\rterm.exe
UninstallDisplayName=rterm
OutputDir=..\dist
OutputBaseFilename=rterm-setup-{#AppVersion}
Compression=lzma2/max
SolidCompression=yes
CloseApplications=yes
RestartApplications=no

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked
Name: "contextmenu"; Description: "Add ""Open rterm here"" to Explorer's right-click menu"; GroupDescription: "Integration:"
Name: "hotkey"; Description: "Open rterm with Ctrl+Alt+T"; GroupDescription: "Integration:"
Name: "defaultterm"; Description: "Use rterm as the Windows default terminal (console programs open in rterm)"; GroupDescription: "Integration:"; Check: WTConsoleAvailable
Name: "startup"; Description: "Start rterm when I sign in"; GroupDescription: "Integration:"; Flags: unchecked
Name: "installnu"; Description: "Install Nushell (rterm's default shell) with winget"; GroupDescription: "Shell:"; Check: NushellMissing

[Files]
Source: "..\target\release\rterm.exe"; DestDir: "{app}"; Flags: ignoreversion
; The ssh helper: rterm puts {app}\shim first on each tab's PATH, so `ssh` gets status and auto-reconnect.
Source: "..\target\release\rterm-ssh.exe"; DestDir: "{app}\shim"; DestName: "ssh.exe"; Flags: ignoreversion
Source: "..\README.md"; DestDir: "{app}"; Flags: ignoreversion isreadme

[Icons]
Name: "{autoprograms}\rterm"; Filename: "{app}\rterm.exe"; HotKey: ctrl+alt+t; Tasks: hotkey
Name: "{autoprograms}\rterm"; Filename: "{app}\rterm.exe"; Tasks: not hotkey
Name: "{autodesktop}\rterm"; Filename: "{app}\rterm.exe"; Tasks: desktopicon

[Registry]
; "Open rterm here" on folders, folder backgrounds and drives (HKA = per-user or all-users, matching the install).
Root: HKA; Subkey: "Software\Classes\Directory\shell\rterm"; ValueType: string; ValueName: ""; ValueData: "Open rterm here"; Flags: uninsdeletekey; Tasks: contextmenu
Root: HKA; Subkey: "Software\Classes\Directory\shell\rterm"; ValueType: string; ValueName: "Icon"; ValueData: "{app}\rterm.exe"; Tasks: contextmenu
Root: HKA; Subkey: "Software\Classes\Directory\shell\rterm\command"; ValueType: string; ValueName: ""; ValueData: """{app}\rterm.exe"" --dir ""%V"""; Tasks: contextmenu
Root: HKA; Subkey: "Software\Classes\Directory\Background\shell\rterm"; ValueType: string; ValueName: ""; ValueData: "Open rterm here"; Flags: uninsdeletekey; Tasks: contextmenu
Root: HKA; Subkey: "Software\Classes\Directory\Background\shell\rterm"; ValueType: string; ValueName: "Icon"; ValueData: "{app}\rterm.exe"; Tasks: contextmenu
Root: HKA; Subkey: "Software\Classes\Directory\Background\shell\rterm\command"; ValueType: string; ValueName: ""; ValueData: """{app}\rterm.exe"" --dir ""%V"""; Tasks: contextmenu
Root: HKA; Subkey: "Software\Classes\Drive\shell\rterm"; ValueType: string; ValueName: ""; ValueData: "Open rterm here"; Flags: uninsdeletekey; Tasks: contextmenu
Root: HKA; Subkey: "Software\Classes\Drive\shell\rterm"; ValueType: string; ValueName: "Icon"; ValueData: "{app}\rterm.exe"; Tasks: contextmenu
Root: HKA; Subkey: "Software\Classes\Drive\shell\rterm\command"; ValueType: string; ValueName: ""; ValueData: """{app}\rterm.exe"" --dir ""%V"""; Tasks: contextmenu
; Start at sign-in.
Root: HKA; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "rterm"; ValueData: """{app}\rterm.exe"""; Flags: uninsdeletevalue; Tasks: startup

[Run]
Filename: "winget.exe"; Parameters: "install --id Nushell.Nushell -e --accept-package-agreements --accept-source-agreements"; StatusMsg: "Installing Nushell..."; Flags: runhidden waituntilterminated; Tasks: installnu
Filename: "{app}\rterm.exe"; Parameters: "--set-default"; StatusMsg: "Making rterm the default terminal..."; Flags: waituntilterminated; Tasks: defaultterm
Filename: "{app}\rterm.exe"; Description: "{cm:LaunchProgram,rterm}"; Flags: nowait postinstall skipifsilent

[UninstallRun]
; Hand the default-terminal choice back to Windows (only if rterm has it).
Filename: "{app}\rterm.exe"; Parameters: "--unset-default"; Flags: waituntilterminated runhidden; RunOnceId: "UnsetDefaultTerminal"

[Code]
// Windows Terminal's console component, which rterm needs to be the default terminal.
function WTConsoleAvailable(): Boolean;
begin
  Result := RegKeyExists(HKLM64, 'SOFTWARE\Classes\PackagedCom\ClassIndex\{2EACA947-7F5F-4CFA-BA87-8F7FBEEFBE69}');
end;

// True when nu.exe can't be found, so the "Install Nushell" task is only offered when needed.
function NushellMissing(): Boolean;
var
  Paths, Dir: String;
  P: Integer;
begin
  Result := True;
  if FileExists(ExpandConstant('{localappdata}\Programs\nu\bin\nu.exe')) or
     FileExists(ExpandConstant('{commonpf64}\nu\bin\nu.exe')) then
  begin
    Result := False;
    exit;
  end;
  Paths := GetEnv('PATH') + ';';
  while Paths <> '' do
  begin
    P := Pos(';', Paths);
    Dir := Copy(Paths, 1, P - 1);
    Delete(Paths, 1, P);
    if (Dir <> '') and FileExists(AddBackslash(Dir) + 'nu.exe') then
    begin
      Result := False;
      exit;
    end;
  end;
end;
