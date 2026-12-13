; EasyTransfer NSIS installer hooks: Windows Explorer right-click
; integration ("Send with EasyTransfer" on a file).
;
; HKCU-only: the installer is per-user (currentUser, no elevation), so no
; admin rights are needed. Idempotent: WriteRegStr overwrites any previous
; values (safe on reinstall/upgrade) and DeleteRegKey is a no-op when the
; key is absent.
;
; The verb launches the app exe with the clicked file path as %1. NOTE: the
; app does not yet consume argv (no single-instance plugin, no process API
; in @tauri-apps/api v2), so the path is currently ignored on launch and
; the file must still be picked in the Send card. Wiring argv -> prefilled
; file selection is future work (see README/docs by integrator).

!macro NSIS_HOOK_POSTINSTALL
  WriteRegStr HKCU "Software\Classes\*\shell\EasyTransfer" "" "Send with EasyTransfer"
  WriteRegStr HKCU "Software\Classes\*\shell\EasyTransfer\command" "" '"$INSTDIR\${MAINBINARYNAME}.exe" "%1"'
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  DeleteRegKey HKCU "Software\Classes\*\shell\EasyTransfer"
!macroend
