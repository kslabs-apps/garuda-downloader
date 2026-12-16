; NSIS installer hooks for DEV builds (tauri.dev.conf.json): registers/unregisters only the
; DEV native messaging host, with no legacy production migration hook.

!macro NSIS_HOOK_POSTINSTALL
  ExecWait '"$INSTDIR\${MAINBINARYNAME}.exe" --register-chrome-host'
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  DeleteRegKey HKCU "Software\Google\Chrome\NativeMessagingHosts\${BUNDLEID}"
  DeleteRegKey HKCU "Software\Microsoft\Edge\NativeMessagingHosts\${BUNDLEID}"
  Delete "$INSTDIR\${BUNDLEID}.json"
!macroend
