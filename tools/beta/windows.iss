; SPDX-License-Identifier: MIT
[Setup]
AppId=PsycloneTM.Dggerino.Beta
AppName=Dggerino Beta
AppVersion={#BetaVersion}
DefaultDirName={localappdata}\Programs\Dggerino Beta
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
OutputDir=..\..\beta
OutputBaseFilename=dggerino-beta-{#BetaVersion}-x64
SetupIconFile=..\..\resources\icon.ico
UninstallDisplayIcon={app}\dggerino-beta.exe

[Files]
Source: "..\..\dist\app.exe"; DestDir: "{app}"; DestName: "dggerino-beta.exe"; Flags: ignoreversion
Source: "..\..\dist\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\dist\THIRD-PARTY-LICENSES.txt"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{userprograms}\Dggerino Beta"; Filename: "{app}\dggerino-beta.exe"
