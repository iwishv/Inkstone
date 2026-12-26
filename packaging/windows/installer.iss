[Setup]
AppId=local.inkstone.editor
AppName=Inkstone
AppVersion={#Version}
DefaultDirName={localappdata}\Programs\Inkstone
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir=..\..\target\dist
OutputBaseFilename=Inkstone-{#Version}-Windows-x64-Setup
SetupIconFile=..\..\target\Inkstone.ico
UninstallDisplayIcon={app}\Inkstone.ico
Compression=lzma2
SolidCompression=yes

[Files]
Source: "..\..\target\release\inkstone.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\target\Inkstone.ico"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\target\runtime\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{userprograms}\Inkstone"; Filename: "{app}\inkstone.exe"; IconFilename: "{app}\Inkstone.ico"
