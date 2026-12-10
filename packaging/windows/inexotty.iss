; Instalador de Inno Setup. Uso: iscc /DAppVersion=0.30 packaging\windows\inexotty.iss
; Sin firma de código: SmartScreen avisará hasta que se firme el ejecutable.
#ifndef AppVersion
  #define AppVersion "0.0"
#endif
[Setup]
AppName=iNexoTTY
AppVersion={#AppVersion}
DefaultDirName={autopf}\iNexoTTY
DefaultGroupName=iNexoTTY
OutputDir=..\..\target\dist
OutputBaseFilename=iNexoTTY-{#AppVersion}-windows-x64-setup
LicenseFile=..\..\LICENSE
ArchitecturesInstallIn64BitMode=x64compatible
ArchitecturesAllowed=x64compatible
PrivilegesRequired=lowest
Compression=lzma2
[Files]
Source: "..\..\target\release\inexotty.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\shell-integration.ps1"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\THIRD_PARTY.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
[Icons]
Name: "{group}\iNexoTTY"; Filename: "{app}\inexotty.exe"
