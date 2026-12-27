[Setup]
AppId=local.inkstone.editor
AppName=Moyink
AppVersion={#Version}
DefaultDirName={localappdata}\Programs\Moyink
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir=..\..\target\dist
OutputBaseFilename=Moyink-{#Version}-Windows-x64-Setup
SetupIconFile=..\..\target\Moyink.ico
UninstallDisplayIcon={app}\Moyink.ico
Compression=lzma2
SolidCompression=yes
CloseApplicationsFilter=*.exe,*.dll,inkstone.exe

[InstallDelete]
Type: files; Name: "{app}\inkstone.exe"; Check: IsInkstoneUpgrade
Type: files; Name: "{app}\Inkstone.ico"; Check: IsInkstoneUpgrade
Type: files; Name: "{userprograms}\Inkstone.lnk"; Check: IsInkstoneUpgrade

[Files]
Source: "..\..\target\release\moyink.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\target\Moyink.ico"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\target\runtime\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{userprograms}\Moyink"; Filename: "{app}\moyink.exe"; IconFilename: "{app}\Moyink.ico"

[Code]
function IsInkstoneUpgrade: Boolean;
var
  OldDir: String;
begin
  Result := RegQueryStringValue(HKCU,
    'Software\Microsoft\Windows\CurrentVersion\Uninstall\local.inkstone.editor_is1',
    'InstallLocation', OldDir) and
    (CompareText(RemoveBackslashUnlessRoot(OldDir), ExpandConstant('{app}')) = 0);
end;
