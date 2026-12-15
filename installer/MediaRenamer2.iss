; Windows installer for Media Renamer (Inno Setup 6.7 or newer, for the dark wizard).
; Build it with installer\build-setup.ps1, which builds the app first and passes the version from Cargo.toml:
;   ISCC.exe /DAppVersion=2.2.0 installer\MediaRenamer2.iss   ->  dist\MediaRenamer2-Setup.exe
;
; Setup installs in Program Files (it asks for admin), for everyone on the computer. Settings stay per
; person in %APPDATA%\MediaRenamer2: Setup reads and writes them as the person who started it, not as admin.
; The app's Update button can't replace a program in Program Files, so an installed copy downloads the new
; release's Setup and runs it with /UPDATE (see src/update.rs): Setup waits for the app to close, installs
; without asking anything, and starts the new version.
; An earlier per-user install (2.2.0 test builds went to %LOCALAPPDATA%\Programs) is removed, settings kept.
; /CURRENTUSER still installs for one person without admin (used for testing).
; Besides installing, it asks where the library folders are and for API keys (both can be skipped) and
; hands the answers to the app (MediaRenamer2.exe --setup-apply), which merges them into its config.json.
; Installing over an existing copy fills the pages in from the current settings first (--setup-export).

#ifndef AppVersion
  #error Pass the version: ISCC /DAppVersion=X.Y.Z (installer\build-setup.ps1 does this from Cargo.toml)
#endif
#define AppExe "MediaRenamer2.exe"
; ISCC /DTestBuild makes a copy with its own ID and name, so testing it never touches a real install.
#ifdef TestBuild
  #define AppGuid "{6F1D3C52-8B7E-4F1A-9C3D-2E5B7A9D4C11}"
  #define AppTitle "Media Renamer TEST"
#else
  #define AppGuid "{6F1D3C52-8B7E-4F1A-9C3D-2E5B7A9D4C10}"
  #define AppTitle "Media Renamer"
#endif

[Setup]
AppId={{#AppGuid}
AppName={#AppTitle}
AppVersion={#AppVersion}
AppVerName=Media Renamer {#AppVersion}
AppPublisher=Vippster
AppPublisherURL=https://github.com/Vippster/media-renamer
AppSupportURL=https://github.com/Vippster/media-renamer/issues
AppUpdatesURL=https://github.com/Vippster/media-renamer/releases
VersionInfoVersion={#AppVersion}
VersionInfoDescription=Media Renamer {#AppVersion} Setup
PrivilegesRequired=admin
PrivilegesRequiredOverridesAllowed=commandline
DefaultDirName={autopf}\{#AppTitle}
DisableWelcomePage=no
DisableProgramGroupPage=yes
UsePreviousAppDir=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir=..\dist
#ifdef TestBuild
OutputBaseFilename=MediaRenamer2-Setup-TEST
#else
OutputBaseFilename=MediaRenamer2-Setup
#endif
SetupIconFile=..\assets\icon.ico
UninstallDisplayIcon={app}\{#AppExe}
UninstallDisplayName={#AppTitle}
Compression=lzma2/max
SolidCompression=yes
; Windows can't close Media Renamer by itself (it ignores the shutdown messages), and closing it
; in the middle of a rename would be unsafe, so PrepareToInstall asks the person to close it.
CloseApplications=no
; The app's Midnight theme: dark wizard, its background colour and pictures drawn from its icon.
WizardStyle=modern dark
WizardBackColor=#0f1520
WizardImageFile=wizard.png
WizardSmallImageFile=small.png

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Messages]
WelcomeLabel2=This installs Media Renamer {#AppVersion} on your computer.%n%nSetup will also ask where your Movies, TV and other library folders are, and for your TheMovieDB and TheTVDB keys if you have them. You can skip both and set them later in Preferences.

[Tasks]
Name: "desktopicon"; Description: "Put a Media Renamer shortcut on the desktop"; GroupDescription: "Shortcuts:"; Flags: unchecked

[Files]
Source: "..\target\release\{#AppExe}"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\{#AppTitle}"; Filename: "{app}\{#AppExe}"
Name: "{autodesktop}\{#AppTitle}"; Filename: "{app}\{#AppExe}"; Tasks: desktopicon

[Run]
Filename: "{app}\{#AppExe}"; Description: "Start Media Renamer"; Flags: nowait postinstall skipifsilent runasoriginaluser
; An update started from the app: start the new version again, as the person (never as admin).
Filename: "{app}\{#AppExe}"; Parameters: "--updated-from ""{param:FROM|}"""; Flags: nowait runasoriginaluser; Check: IsAppUpdate

[UninstallDelete]
; Left by the app's Update button while it swaps in a new version.
Type: files; Name: "{app}\{#AppExe}.old"
Type: files; Name: "{app}\.MediaRenamer2-update.new"
Type: files; Name: "{app}\.MediaRenamer2-update.new.part"
; Settings and history in %APPDATA%\MediaRenamer2 are kept, so a reinstall picks them up again.

[Code]
const
  CategoryCount = 6;
  KeyCount = 3;

var
  FoldersPage: TWizardPage;
  FolderEdits: array[0..5] of TNewEdit;
  KeysPage: TInputQueryWizardPage;
  CategoryIds: array[0..5] of String;
  CategoryLabels: array[0..5] of String;
  KeyIds: array[0..2] of String;
  SettingsRead: Boolean;

{ /UPDATE: started by the app's Update button. }
function IsAppUpdate: Boolean;
var
  I: Integer;
begin
  Result := False;
  for I := 1 to ParamCount do
    if CompareText(ParamStr(I), '/UPDATE') = 0 then
      Result := True;
end;

{ Value of "key=..." in the lines the app wrote with --setup-export. }
function ExportedValue(Lines: TArrayOfString; Key: String): String;
var
  I: Integer;
begin
  Result := '';
  for I := 0 to GetArrayLength(Lines) - 1 do
    if Pos(Key + '=', Lines[I]) = 1 then
    begin
      Result := Copy(Lines[I], Length(Key) + 2, MaxInt);
      Exit;
    end;
end;

{ Asks the new app for the current settings, so installing over an existing copy shows them. }
procedure ReadCurrentSettings;
var
  Exe, OutFile: String;
  Lines: TArrayOfString;
  Code, I: Integer;
begin
  SettingsRead := False;
  try
    ExtractTemporaryFile('{#AppExe}');
    Exe := ExpandConstant('{tmp}\{#AppExe}');
    OutFile := ExpandConstant('{tmp}\current-settings.txt');
    if ExecAsOriginalUser(Exe, '--setup-export "' + OutFile + '"', '', SW_HIDE, ewWaitUntilTerminated, Code) and (Code = 0)
       and LoadStringsFromFile(OutFile, Lines) then
    begin
      if GetArrayLength(Lines) > 0 then
        StringChangeEx(Lines[0], #$FEFF, '', True);
      for I := 0 to CategoryCount - 1 do
        FolderEdits[I].Text := ExportedValue(Lines, 'folder.' + CategoryIds[I]);
      for I := 0 to KeyCount - 1 do
        KeysPage.Values[I] := ExportedValue(Lines, KeyIds[I]);
      SettingsRead := True;
      DeleteFile(OutFile);
    end;
  except
    Log('Could not read the current settings: ' + GetExceptionMessage);
  end;
end;

procedure BrowseClick(Sender: TObject);
var
  I: Integer;
  Dir: String;
begin
  I := TNewButton(Sender).Tag;
  Dir := Trim(FolderEdits[I].Text);
  if BrowseForFolder('Choose your ' + CategoryLabels[I] + ' folder:', Dir, True) then
    FolderEdits[I].Text := Dir;
end;

{ One row per library category: name, folder, Browse. Every row may stay empty. }
procedure CreateFoldersPage;
var
  Intro, Lbl: TNewStaticText;
  Btn: TNewButton;
  I, Y, LabelW, BtnW: Integer;
begin
  FoldersPage := CreateCustomPage(wpSelectTasks, 'Library folders', 'Where should renamed files go?');
  Intro := TNewStaticText.Create(FoldersPage);
  Intro.Parent := FoldersPage.Surface;
  Intro.AutoSize := False;
  Intro.WordWrap := True;
  Intro.Width := FoldersPage.SurfaceWidth;
  Intro.Height := ScaleY(48);
  Intro.Caption := 'Media Renamer can sort each renamed file into the matching folder, for example a media ' +
    'server''s share on your NAS. Fill in the folders you have and leave the rest empty, or leave them all ' +
    'empty to skip this. You can change them later in Preferences › Library.';
  LabelW := ScaleX(108);
  BtnW := ScaleX(80);
  Y := Intro.Top + Intro.Height + ScaleY(8);
  for I := 0 to CategoryCount - 1 do
  begin
    Lbl := TNewStaticText.Create(FoldersPage);
    Lbl.Parent := FoldersPage.Surface;
    Lbl.Caption := CategoryLabels[I];
    Lbl.Left := 0;
    Lbl.Top := Y + ScaleY(4);
    FolderEdits[I] := TNewEdit.Create(FoldersPage);
    FolderEdits[I].Parent := FoldersPage.Surface;
    FolderEdits[I].Left := LabelW;
    FolderEdits[I].Top := Y;
    FolderEdits[I].Width := FoldersPage.SurfaceWidth - LabelW - BtnW - ScaleX(8);
    Btn := TNewButton.Create(FoldersPage);
    Btn.Parent := FoldersPage.Surface;
    Btn.Caption := 'Browse...';
    Btn.Tag := I;
    Btn.OnClick := @BrowseClick;
    Btn.Left := FoldersPage.SurfaceWidth - BtnW;
    Btn.Width := BtnW;
    Btn.Top := Y - ScaleY(1);
    Btn.Height := FolderEdits[I].Height + ScaleY(2);
    Y := Y + FolderEdits[I].Height + ScaleY(9);
  end;
end;

procedure InitializeWizard;
begin
  CategoryIds[0] := 'movies';
  CategoryIds[1] := 'animated_movies';
  CategoryIds[2] := 'tv';
  CategoryIds[3] := 'animated_tv';
  CategoryIds[4] := 'anime';
  CategoryIds[5] := 'documentaries';
  CategoryLabels[0] := 'Movies';
  CategoryLabels[1] := 'Animated Movies';
  CategoryLabels[2] := 'TV Shows';
  CategoryLabels[3] := 'Animated TV';
  CategoryLabels[4] := 'Anime';
  CategoryLabels[5] := 'Documentaries';
  KeyIds[0] := 'tmdb_api_key';
  KeyIds[1] := 'tvdb_api_key';
  KeyIds[2] := 'tvdb_pin';

  CreateFoldersPage;

  KeysPage := CreateInputQueryPage(FoldersPage.ID,
    'API keys', 'Do you have TheMovieDB or TheTVDB keys?',
    'Movies are looked up on TheMovieDB, which needs a free key from themoviedb.org/settings/api. ' +
    'TV shows work without a key (TVmaze); TheTVDB is optional. Leave these empty to skip; ' +
    'you can add keys later in Preferences › Databases.');
  KeysPage.Add('TheMovieDB API key (v3 key or v4 token):', True);
  KeysPage.Add('TheTVDB API key:', True);
  KeysPage.Add('TheTVDB subscriber PIN (only if your key needs one):', True);

  ReadCurrentSettings;
end;

{ Folders are optional, but one that's filled in has to look like a folder. }
function NextButtonClick(CurPageID: Integer): Boolean;
var
  I: Integer;
  V: String;
begin
  Result := True;
  { A silent install (an update from the app, or /SILENT) shows no pages and keeps the folders already set:
    nothing to check, and no question may wait for an answer nobody can give (an offline NAS, say). }
  if WizardSilent then
    Exit;
  if CurPageID = FoldersPage.ID then
    for I := 0 to CategoryCount - 1 do
    begin
      V := Trim(FolderEdits[I].Text);
      FolderEdits[I].Text := V;
      if (V <> '') and not ((Copy(V, 1, 2) = '\\') or (Copy(V, 2, 2) = ':\') or (V = Copy(V, 1, 1) + ':')) then
      begin
        MsgBox('"' + V + '" isn''t a folder. Use a full path such as D:\Movies or \\NAS\Media\Movies, or leave it empty.', mbError, MB_OK);
        Result := False;
        Exit;
      end;
      if (V <> '') and not DirExists(V) then
        if MsgBox('Can''t find ' + V + ' right now.' + #13#10#13#10 +
                  'Use it anyway? (A NAS that''s switched off is fine; Media Renamer checks again when it sorts.)',
                  mbConfirmation, MB_YESNO) = IDNO then
        begin
          Result := False;
          Exit;
        end;
    end;
end;

{ Hands the answers to the app, which merges them into its settings. }
procedure ApplySettings;
var
  Lines: TArrayOfString;
  ChoicesFile: String;
  I, N, Code: Integer;
begin
  { An update asks nothing, so there's nothing to change. }
  if IsAppUpdate then
    Exit;
  SetArrayLength(Lines, CategoryCount + KeyCount + 1);
  N := 0;
  if SettingsRead then
  begin
    { The pages showed the current settings, so an emptied field means "remove it". }
    Lines[N] := 'mode=replace';
    N := N + 1;
  end;
  for I := 0 to CategoryCount - 1 do
  begin
    Lines[N] := 'folder.' + CategoryIds[I] + '=' + Trim(FolderEdits[I].Text);
    N := N + 1;
  end;
  for I := 0 to KeyCount - 1 do
  begin
    Lines[N] := KeyIds[I] + '=' + Trim(KeysPage.Values[I]);
    N := N + 1;
  end;
  SetArrayLength(Lines, N);
  ChoicesFile := ExpandConstant('{tmp}\setup-choices.txt');
  if not SaveStringsToUTF8File(ChoicesFile, Lines, False) then
    Exit;
  { The app deletes the file once it has read it (it can hold API keys). }
  if not ExecAsOriginalUser(ExpandConstant('{app}\{#AppExe}'), '--setup-apply "' + ChoicesFile + '"', '', SW_HIDE,
              ewWaitUntilTerminated, Code) or (Code <> 0) then
    SuppressibleMsgBox('Media Renamer is installed, but its library folders and keys couldn''t be saved. ' +
                       'You can set them in Preferences.', mbInformation, MB_OK, IDOK);
  DeleteFile(ChoicesFile);
end;

{ Media Renamer's window title is "Media Renamer 2.0". }
function AppIsOpen: Boolean;
begin
  Result := FindWindowByWindowName('Media Renamer 2.0') <> 0;
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Waited: Integer;
begin
  Result := '';
  { The app starts an update and then closes, which takes a moment. }
  Waited := 0;
  while IsAppUpdate and AppIsOpen and (Waited < 30) do
  begin
    Sleep(500);
    Waited := Waited + 1;
  end;
  while AppIsOpen do
  begin
    if WizardSilent then
    begin
      Result := 'Media Renamer is open. Close it and run Setup again.';
      Exit;
    end;
    if MsgBox('Media Renamer is open. Finish what it''s doing and close it, then try again.',
              mbError, MB_RETRYCANCEL) = IDCANCEL then
    begin
      Result := 'Media Renamer is still open. Close it, then click Back and Next to try again.';
      Exit;
    end;
    Sleep(500);
  end;
end;

{ Removes a per-user install of Media Renamer (as the 2.2.0 test builds made), keeping its settings, so
  there is one copy and one entry in Installed apps. }
procedure RemovePerUserCopy;
var
  Uninstaller: String;
  Code: Integer;
begin
  if not IsAdminInstallMode then
    Exit;
  if RegQueryStringValue(HKCU, 'Software\Microsoft\Windows\CurrentVersion\Uninstall\{#AppGuid}_is1',
                         'UninstallString', Uninstaller) then
  begin
    Uninstaller := RemoveQuotes(Uninstaller);
    Log('Removing the per-user copy: ' + Uninstaller);
    if FileExists(Uninstaller) then
      ExecAsOriginalUser(Uninstaller, '/VERYSILENT /SUPPRESSMSGBOXES /NORESTART', '', SW_HIDE, ewWaitUntilTerminated, Code);
  end;
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  if CurStep = ssInstall then
    RemovePerUserCopy;
  if CurStep = ssPostInstall then
    ApplySettings;
end;
