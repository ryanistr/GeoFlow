[Setup]
AppName=GeoFlow
AppVersion=2.0.0
DefaultDirName={localappdata}\Programs\GeoFlow
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
OutputBaseFilename=GeoFlow-Setup
OutputDir=.
Compression=lzma2
SolidCompression=yes

[Files]
Source: "bundle\*"; DestDir: "{app}"; Flags: recursesubdirs ignoreversion

[Dirs]
Name: "{userdocs}\GeoFlow\Input"
Name: "{userdocs}\GeoFlow\Output"

[Icons]
Name: "{userprograms}\GeoFlow"; Filename: "{app}\geoflow.exe"; WorkingDir: "{userdocs}\GeoFlow"
