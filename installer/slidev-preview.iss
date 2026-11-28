; Inno Setup installer for Slidev Packager (Windows).
;
; Build via installer/build-installer.ps1, or directly:
;   ISCC.exe installer\slidev-preview.iss
; Requires Inno Setup 6.3+ (UTF-8 without BOM) with ISPP.

; Version of slidev-preview.exe / slidev-pack.exe; keep in sync with
; [workspace.package] version in Cargo.toml. build-installer.ps1 passes the
; real value via /D, this is only the fallback for bare ISCC runs.
#ifndef MyAppVersion
  #define MyAppVersion "0.1.0"
#endif

#define MyAppName "Slidev Preview"
#define MyAppExeName "slidev-preview.exe"
; Stable AppId: uninstall + upgrade detection rely on it across versions.
#define MyAppId "{{6C4B4D64-FC7E-4F0B-A745-9AFD4DCC39E8}"
; ProgID the app itself writes for its per-user association
; (crates/slidev-preview/src/association.rs, HKCU\Software\Classes).
; Reusing it keeps the installer and the in-app settings toggle consistent.
#define MyDeckProgId "SlidevDeck.Document"
; Mutex created by tauri-plugin-single-instance: "<identifier>-sim"
; (semver feature not enabled).
#define MyAppMutex "io.github.higersky.slidev-preview-sim"

[Setup]
AppId={#MyAppId}
AppName={#MyAppName}
AppVersion={#MyAppVersion}
AppPublisher=Slidev Packager
; Blocks setup while a running instance holds the single-instance mutex;
; the default "close the application" wizard page then handles it.
AppMutex={#MyAppMutex}
DefaultDirName={userpf}\{#MyAppName}
; Per-user install under %LocalAppData%\Programs: no admin rights needed.
PrivilegesRequired=lowest
; x64 builds of the Rust binaries.
ArchitecturesAllowed=x64compatible
; Reinstalling over itself is the normal flow: keep the previous directory
; and do not prompt "directory exists".
UsePreviousAppDir=yes
DirExistsWarning=no
DisableProgramGroupPage=yes
UninstallDisplayName={#MyAppName}
UninstallDisplayIcon={app}\{#MyAppExeName}
SetupIconFile=..\crates\slidev-preview\icons\icon.ico
OutputDir=..\target\installer
OutputBaseFilename=slidev-packager-{#MyAppVersion}-x64-setup
WizardStyle=modern
Compression=lzma2/max
SolidCompression=yes
; HKCU Environment\Path changes: broadcast WM_SETTINGCHANGE to Explorer.
ChangesEnvironment=yes
; File association changes: refresh shell icon caches after (un)install.
ChangesAssociations=yes
; Tauri 2 / WebView2 only support Windows 10+; Win 7/8 must not install.
MinVersion=10.0

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"
Name: "chinesesimplified"; MessagesFile: "compiler:Languages\ChineseSimplified.isl"

; Localized task descriptions; language-prefixed entries are
; "<language name>.<message>", the name matching the [Languages] entry.
; Missing languages fall back to the unprefixed default.
[CustomMessages]
AssociateTask=Associate .slidevdeck files with Slidev Preview
AddPathTask=Add install directory to PATH (slidev-pack command)
chinesesimplified.AssociateTask=将 .slidevdeck 文件关联到 Slidev Preview
chinesesimplified.AddPathTask=将安装目录加入 PATH（slidev-pack 命令）

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked
Name: "associate"; Description: "{cm:AssociateTask}"
Name: "addtopath"; Description: "{cm:AddPathTask}"

[Code]
// The GUI embeds WebView2, which needs the Evergreen WebView2 Runtime.
// Per Microsoft's detection guidance: at least one of the per-machine /
// per-user EdgeUpdate "pv" values must exist and be greater than 0.0.0.0.
function WebView2RuntimeInstalled(): Boolean;
var
    Version: string;
begin
    if RegQueryStringValue(HKEY_LOCAL_MACHINE,
        'SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}',
        'pv', Version) and (Version > '0.0.0.0') then
        Result := True
    else if RegQueryStringValue(HKEY_CURRENT_USER,
        'Software\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}',
        'pv', Version) and (Version > '0.0.0.0') then
        Result := True
    else
        Result := False;
end;

function InitializeSetup(): Boolean;
var
    ErrorCode: Integer;
begin
    Result := True;
    if not WebView2RuntimeInstalled() then
    begin
        if MsgBox(
            'Slidev Preview needs the Microsoft Edge WebView2 Runtime, which is not installed.' + #13#10#13#10 +
            'Click OK to open the official download page (go.microsoft.com/fwlink), then rerun this installer after installing the runtime.',
            mbConfirmation, MB_OKCANCEL) = IDOK then
            ShellExec('open', 'https://go.microsoft.com/fwlink/p/?LinkId=2124703', '', '', SW_SHOWNORMAL, ewNoWait, ErrorCode);
        // The runtime is still missing; let the user install it first.
        Result := False;
    end;
end;

[Files]
Source: "..\target\release\slidev-preview.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\target\release\slidev-pack.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\crates\slidev-preview\icons\icon.ico"; DestDir: "{app}"; DestName: "slidev-preview.ico"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"
Name: "{autodesktop}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; Tasks: desktopicon

[Registry]
; Per-user .slidevdeck association, same shape the app writes itself:
; HKCU\Software\Classes\SlidevDeck.Document + .slidevdeck default value.
; uninsdeletekey on the ProgID key: removed at uninstall; if the app
; re-registered itself in the meantime, it rewrites the same values anyway.
; uninsdeletekeyifempty on .slidevdeck: only removed if nothing else was
; added beneath it.
Root: HKCU; Subkey: "Software\Classes\{#MyDeckProgId}"; ValueType: string; ValueData: "Slidev Deck"; Tasks: associate; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\{#MyDeckProgId}\DefaultIcon"; ValueType: string; ValueData: "{app}\{#MyAppExeName},0"; Tasks: associate; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\{#MyDeckProgId}\shell\open\command"; ValueType: string; ValueData: """{app}\{#MyAppExeName}"" ""%1"""; Tasks: associate; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\.slidevdeck"; ValueType: string; ValueData: "{#MyDeckProgId}"; Tasks: associate; Flags: uninsdeletekeyifempty uninsdeletevalue
; Append {app} to the per-user PATH. expandsz keeps any %VAR% references in
; the existing value working; preservestringtype keeps an existing REG_SZ
; value as REG_SZ instead of rewriting its type.
Root: HKCU; Subkey: "Environment"; ValueType: expandsz; ValueName: "Path"; ValueData: "{olddata};{app}"; Tasks: addtopath; Flags: preservestringtype

[Code]
// The declarative PATH entry above cannot remove just its own segment at
// uninstall (uninsdeletevalue would wipe the whole Path value), so this pads
// the value with semicolons and removes the ";<appdir>;" segment verbatim.
// TStringList.DelimitedText must NOT be used here: its getter quotes
// entries containing spaces, corrupting paths like "...\Microsoft VS Code\bin".
procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
    Path, Padded, Trimmed: string;
    AppDir: string;
begin
    if CurUninstallStep <> usUninstall then
        exit;
    Log('PATH cleanup: CurUninstallStepChanged entered');
    AppDir := ExpandConstant('{app}');
    if not RegQueryStringValue(HKEY_CURRENT_USER, 'Environment', 'Path', Path) then
    begin
        Log('PATH cleanup: no Path value, exiting');
        exit;
    end;
    Padded := ';' + Path + ';';
    Trimmed := Padded;
    // StringChangeEx replaces all occurrences and leaves every other entry
    // byte-for-byte intact. True enables DBCS support for install dirs
    // containing double-byte characters (e.g. Chinese user names).
    StringChangeEx(Trimmed, ';' + AppDir + ';', ';', True);
    if Trimmed = Padded then
    begin
        Log('PATH cleanup: install dir not on PATH');
        exit; // install dir not on PATH (task was not selected)
    end;
    // Strip exactly the semicolons added above.
    Delete(Trimmed, 1, 1);
    Delete(Trimmed, Length(Trimmed), 1);
    // Keep the value type workable: REG_EXPAND_SZ when %VAR% references
    // remain, plain REG_SZ otherwise.
    if Pos('%', Trimmed) > 0 then
        RegWriteExpandStringValue(HKEY_CURRENT_USER, 'Environment', 'Path', Trimmed)
    else
        RegWriteStringValue(HKEY_CURRENT_USER, 'Environment', 'Path', Trimmed);
    Log('PATH cleanup: removed install dir from PATH');
end;
