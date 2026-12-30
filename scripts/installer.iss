; Built by package.ps1. Installs for the current Windows user, so updates need no administrator.
#ifndef Version
  #error Run scripts\package.ps1
#endif
[Setup]
; Never change AppId: updates and the uninstaller find the installation by it.
AppId=SearchIt
AppName=SearchIt
AppVersion={#Version}
AppPublisher=SearchIt
DefaultDirName={localappdata}\Programs\SearchIt
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.17763
AppMutex=SearchItRunning
UninstallDisplayIcon={app}\searchit.exe
UninstallDisplayName=SearchIt
SetupIconFile=..\assets\searchit.ico
WizardStyle=modern dynamic
Compression=lzma2/max
SolidCompression=yes
OutputDir=..\target
OutputBaseFilename=SearchIt-Setup

[Tasks]
Name: desktopicon; Description: "Create a desktop shortcut"

[Files]
Source: "{#Files}\*"; DestDir: "{app}"; Flags: recursesubdirs ignoreversion

[InstallDelete]
; Older releases used a standalone Servo executable.
Type: files; Name: "{app}\searchit-servo.exe"
; Files a newer uBlock Origin no longer has.
Type: filesandordirs; Name: "{app}\uBlock0.chromium"

[Icons]
Name: "{autoprograms}\SearchIt"; Filename: "{app}\searchit.exe"
Name: "{autodesktop}\SearchIt"; Filename: "{app}\searchit.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\searchit.exe"; Parameters: "--register"
Filename: "{app}\searchit.exe"; Description: "Open SearchIt"; Flags: postinstall nowait skipifsilent

[UninstallRun]
Filename: "{app}\searchit.exe"; Parameters: "--unregister"; RunOnceId: "Unregister"

[UninstallDelete]
; SearchIt writes these itself, or replaces them when it updates.
Type: filesandordirs; Name: "{app}\uBlock0.chromium"
Type: filesandordirs; Name: "{app}\update"
Type: files; Name: "{app}\filters-*.bin"

[Code]
procedure CurUninstallStepChanged(Step: TUninstallStep);
begin
  if (Step = usPostUninstall) and DirExists(ExpandConstant('{localappdata}\SearchIt')) then
    if SuppressibleMsgBox('Also delete your bookmarks, history, saved passwords and sign-ins?' + #13#10#13#10 +
      'Choose No to keep them for the next time you install SearchIt.', mbConfirmation, MB_YESNO or MB_DEFBUTTON2, IDNO) = IDYES then
      DelTree(ExpandConstant('{localappdata}\SearchIt'), True, True, True);
end;
