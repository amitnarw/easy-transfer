; EasyTransfer NSIS installer hooks: Windows Explorer right-click
; integration ("Send with EasyTransfer" on a file).
;
; HKCU-only: the installer is per-user (currentUser, no elevation), so no
; admin rights are needed. Idempotent: WriteRegStr overwrites any previous
; values (safe on reinstall/upgrade) and DeleteRegKey is a no-op when the
; key is absent.
;
; The verb launches the app exe with the clicked file path as %1. The app
; consumes it at startup: main() captures existing-file argv into
; SharedState.pending_files before the webview starts, and the frontend
; drains it once via take_pending_files into the Send card selection
; (with sizes), logging "Received from Explorer: N file(s) queued".
; Multi-select in Explorer passes only the first file as %1. If an
; instance is already running, the new launch instead detects it via
; the \\.\pipe\easytransfer-launch named pipe, forwards its file
; args to the running instance (queued in its Send card), and exits
; without opening a second window.

!macro NSIS_HOOK_POSTINSTALL
  WriteRegStr HKCU "Software\Classes\*\shell\EasyTransfer" "" "Send with EasyTransfer"
  WriteRegStr HKCU "Software\Classes\*\shell\EasyTransfer\command" "" '"$INSTDIR\${MAINBINARYNAME}.exe" "%1"'
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  DeleteRegKey HKCU "Software\Classes\*\shell\EasyTransfer"
!macroend
