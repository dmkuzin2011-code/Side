; Inno Setup script for the Side Windows installer.
;
; Build locally (Inno Setup 6):
;   iscc installer\side.iss /DMyAppVersion=0.1.5 /DMyReleaseDir=..\target\release
;
; The installer is per-user (no admin rights), bundles side.exe and pack.exe,
; and adds the install directory to the user PATH.

#define MyAppName "Side"
#define MyAppPublisher "dmkuzin2011-code"
#ifndef MyAppVersion
  #define MyAppVersion "0.0.0"
#endif
#ifndef MyReleaseDir
  #define MyReleaseDir "..\target\release"
#endif

[Setup]
AppId={{F53BF856-04A2-427D-9868-898476C780E5}
AppName={#MyAppName}
AppVersion={#MyAppVersion}
AppVerName={#MyAppName} {#MyAppVersion}
AppPublisher={#MyAppPublisher}
DefaultDirName={localappdata}\Side
DefaultGroupName={#MyAppName}
DisableProgramGroupPage=yes
DisableDirPage=no
DisableWelcomePage=no
PrivilegesRequired=lowest
OutputDir=..\dist
OutputBaseFilename=side-{#MyAppVersion}-windows-setup
SetupIconFile=assets\side.ico
WizardImageFile=assets\side-wizard.bmp
WizardSmallImageFile=assets\side-small.bmp
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
WizardSizePercent=150,150
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
UninstallDisplayName={#MyAppName} {#MyAppVersion}
SetupLogging=yes

[Messages]
WelcomeLabel2=This will install [name/ver] on your computer.

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"
Name: "russian"; MessagesFile: "compiler:Languages\Russian.isl"

[Files]
Source: "{#MyReleaseDir}\side.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#MyReleaseDir}\pack.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE.txt"; DestDir: "{app}"; Flags: ignoreversion

[Code]
procedure AddToPath();
var
  OrigPath, AppDir, Checked: string;
begin
  AppDir := ExpandConstant('{app}');
  if not RegQueryStringValue(HKCU, 'Environment', 'Path', OrigPath) then
    OrigPath := '';
  if (Length(OrigPath) > 0) and (Copy(OrigPath, Length(OrigPath), 1) = ';') then
    Delete(OrigPath, Length(OrigPath), 1);
  Checked := ';' + Uppercase(OrigPath) + ';';
  if Pos(';' + Uppercase(AppDir) + ';', Checked) = 0 then
  begin
    if OrigPath = '' then
      OrigPath := AppDir
    else
      OrigPath := OrigPath + ';' + AppDir;
    RegWriteExpandStringValue(HKCU, 'Environment', 'Path', OrigPath);
  end;
end;

procedure RemoveFromPath();
var
  OrigPath, AppDir, UpperPath, Needle: string;
  P: Integer;
begin
  if not RegQueryStringValue(HKCU, 'Environment', 'Path', OrigPath) then
    exit;
  AppDir := ExpandConstant('{app}');
  UpperPath := ';' + Uppercase(OrigPath) + ';';
  Needle := ';' + Uppercase(AppDir) + ';';
  P := Pos(Needle, UpperPath);
  while P > 0 do
  begin
    OrigPath := ';' + OrigPath + ';';
    Delete(OrigPath, P, Length(AppDir) + 1);
    if Copy(OrigPath, 1, 1) = ';' then
      Delete(OrigPath, 1, 1);
    if (Length(OrigPath) > 0) and (Copy(OrigPath, Length(OrigPath), 1) = ';') then
      Delete(OrigPath, Length(OrigPath), 1);
    UpperPath := ';' + Uppercase(OrigPath) + ';';
    P := Pos(Needle, UpperPath);
  end;
  RegWriteExpandStringValue(HKCU, 'Environment', 'Path', OrigPath);
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  if CurStep = ssPostInstall then
    AddToPath();
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep = usUninstall then
    RemoveFromPath();
end;
