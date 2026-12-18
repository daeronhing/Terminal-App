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
Name: "installnu"; Description: "Install Nushell (rterm's default shell) with winget"; GroupDescription: "Shell:"; Check: NushellMissing

[Files]
Source: "..\target\release\rterm.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\README.md"; DestDir: "{app}"; Flags: ignoreversion isreadme

[Icons]
Name: "{autoprograms}\rterm"; Filename: "{app}\rterm.exe"
Name: "{autodesktop}\rterm"; Filename: "{app}\rterm.exe"; Tasks: desktopicon

[Run]
Filename: "winget.exe"; Parameters: "install --id Nushell.Nushell -e --accept-package-agreements --accept-source-agreements"; StatusMsg: "Installing Nushell..."; Flags: runhidden waituntilterminated; Tasks: installnu
Filename: "{app}\rterm.exe"; Description: "{cm:LaunchProgram,rterm}"; Flags: nowait postinstall skipifsilent

[Code]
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
