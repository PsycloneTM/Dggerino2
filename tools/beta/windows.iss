; SPDX-License-Identifier: MIT
#ifndef ArchAllowed
  #define ArchAllowed "x64compatible"
#endif
#ifndef OutputName
  #define OutputName "Dggerino.Nightly.Installer"
#endif
[Setup]
AppId=PsycloneTM.Dggerino.Beta
AppName=Dggerino Beta
AppVersion={#BetaVersion}
DefaultDirName={localappdata}\Programs\Dggerino Beta
PrivilegesRequired=lowest
ArchitecturesAllowed={#ArchAllowed}
OutputDir=..\..\beta
OutputBaseFilename={#OutputName}
SetupIconFile=..\..\resources\icon.ico
UninstallDisplayIcon={app}\dggerino-beta.exe

[Files]
Source: "..\..\dist\app.exe"; DestDir: "{app}"; DestName: "dggerino-beta.exe"; Flags: ignoreversion
Source: "..\..\dist\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\dist\THIRD-PARTY-LICENSES.txt"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
; Windows shows the notifications of an application whose entry has its ID (windows.rs, APP_ID)
Name: "{userprograms}\Dggerino Beta"; Filename: "{app}\dggerino-beta.exe"; AppUserModelID: "DGG.Dggerino"

[Run]
; also after the silent install of an update
Filename: "{app}\dggerino-beta.exe"; Description: "Start Dggerino Beta"; Flags: nowait postinstall
