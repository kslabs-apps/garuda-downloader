; NSIS installer hooks (tauri.windows.conf.json: bundle.windows.nsis.installerHooks).
; Migrates a previous production "KS Download Manager" install, and registers the Chrome
; extension's native messaging host (docs/release-plan.md, section 4.2).

; Production only: before installing Garuda Downloader, silently uninstall any previous
; production "KS Download Manager" from $LOCALAPPDATA\KS Download Manager.
; DEV builds use hooks-dev.nsh and never run this; com.ks.downloadmanager data in %APPDATA% is kept.
!macro NSIS_HOOK_PREINSTALL
  StrCmp "${BUNDLEID}" "com.ks.downloadmanager" 0 _ks_skip_old_uninstall
  ClearErrors
  ReadRegStr $0 HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\KS Download Manager" "UninstallString"
  IfErrors _ks_skip_old_uninstall
  StrCmp $0 "" _ks_skip_old_uninstall
  ; Strip optional surrounding double quotes from UninstallString.
  StrCpy $1 $0 1
  StrCmp $1 '"' 0 _ks_no_lead_quote
    StrCpy $0 $0 "" 1
  _ks_no_lead_quote:
  StrCpy $1 $0 1 -1
  StrCmp $1 '"' 0 _ks_no_tail_quote
    StrCpy $0 $0 -1
  _ks_no_tail_quote:
  GetFullPathName $0 $0
  IfErrors _ks_skip_old_uninstall
  GetFullPathName $1 "$LOCALAPPDATA\KS Download Manager\uninstall.exe"
  IfErrors _ks_skip_old_uninstall
  StrCmp $0 $1 0 _ks_skip_old_uninstall
  IfFileExists "$1" 0 _ks_skip_old_uninstall
    ; _?= must be the last unquoted argument so ExecWait blocks until uninstall finishes.
    ExecWait '"$1" /S _?=$LOCALAPPDATA\KS Download Manager'
    Delete "$1"
    RMDir "$LOCALAPPDATA\KS Download Manager"
  _ks_skip_old_uninstall:
!macroend

; After the files are in place: the app writes its host manifest next to itself and names
; it in HKCU\Software\Google\Chrome\NativeMessagingHosts\com.ks.downloadmanager (and under
; HKCU\Software\Microsoft\Edge\NativeMessagingHosts when Edge is installed), then exits
; (src-tauri/src/handoff.rs). The app does the same at every start, so nothing is lost if
; this step is skipped.
!macro NSIS_HOOK_POSTINSTALL
  ExecWait '"$INSTDIR\${MAINBINARYNAME}.exe" --register-chrome-host'
!macroend

; Before the files go: remove the registrations and the manifest, so no browser finds
; a host that is not there. Downloads and settings are left to the uninstaller's own choice.
!macro NSIS_HOOK_PREUNINSTALL
  ; The host is named after the bundle identifier (BUNDLEID, from Tauri's installer script), so
  ; the DEV build's uninstaller removes only the DEV host (com.ks.downloadmanager.dev).
  DeleteRegKey HKCU "Software\Google\Chrome\NativeMessagingHosts\${BUNDLEID}"
  DeleteRegKey HKCU "Software\Microsoft\Edge\NativeMessagingHosts\${BUNDLEID}"
  Delete "$INSTDIR\${BUNDLEID}.json"
!macroend
