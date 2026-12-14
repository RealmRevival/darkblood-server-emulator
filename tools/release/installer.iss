; SPDX-License-Identifier: AGPL-3.0-only
; Inno Setup script for the Dark Blood emulator. tools/release/package.ps1 passes
; /DAppVersion=<version> /DSourceDir=<staged package folder> /DOutputDir=<dir> /DOutputName=<file name>.
; A per-user install into %LOCALAPPDATA%\Programs needs no administrator rights and stays
; writable, so the launcher can update it in place and keep data/ and research/ next to it.
; The launcher recognises an installed copy by unins000.exe and then updates through the
; setup program (emu-launcher-core), which runs it with /SILENT /CLOSEAPPLICATIONS.

#ifndef AppVersion
  #define AppVersion "0.0.0-dev"
#endif
#ifndef SourceDir
  #define SourceDir "..\..\dist\stage\DarkBlood-Emulator"
#endif
#ifndef OutputDir
  #define OutputDir "..\..\dist"
#endif
#ifndef OutputName
  #define OutputName "DarkBlood-Emulator-setup"
#endif

[Setup]
AppId={{9B1E4C27-5D3A-4F86-A0C2-7E4D61B3F958}
AppName=Dark Blood Emulator
AppVersion={#AppVersion}
AppVerName=Dark Blood Emulator {#AppVersion}
AppPublisher=darkblood-server-emulator contributors
AppPublisherURL=https://github.com/RealmRevival/darkblood-server-emulator
AppSupportURL=https://github.com/RealmRevival/darkblood-server-emulator/issues
AppUpdatesURL=https://github.com/RealmRevival/darkblood-server-emulator/releases
LicenseFile={#SourceDir}\LICENSE
DefaultDirName={localappdata}\Programs\Dark Blood Emulator
DefaultGroupName=Dark Blood Emulator
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
CloseApplications=yes
RestartApplications=no
OutputDir={#OutputDir}
OutputBaseFilename={#OutputName}
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
SetupIconFile={#SourceDir}\assets\ui\darkblood.ico
UninstallDisplayIcon={app}\DarkBloodLauncher.exe

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"

[Files]
Source: "{#SourceDir}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{group}\Dark Blood Emulator"; Filename: "{app}\DarkBloodLauncher.exe"; WorkingDir: "{app}"
Name: "{group}\Uninstall Dark Blood Emulator"; Filename: "{uninstallexe}"
Name: "{userdesktop}\Dark Blood Emulator"; Filename: "{app}\DarkBloodLauncher.exe"; WorkingDir: "{app}"; Tasks: desktopicon

[Run]
; Also runs after a silent update started by the launcher, which then reopens.
Filename: "{app}\DarkBloodLauncher.exe"; Description: "{cm:LaunchProgram,Dark Blood Emulator}"; WorkingDir: "{app}"; Flags: nowait postinstall

[UninstallDelete]
; Characters (data\), the client folder (research\) and settings stay unless the user removes them.
Type: filesandordirs; Name: "{app}\.update_staging"
