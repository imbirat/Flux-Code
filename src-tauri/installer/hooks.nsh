; Flux Code NSIS installer hooks.
;
; The bundled Tauri NSIS template already offers an optional desktop shortcut
; on the finish page, writes the Start menu entry and registers the uninstaller.
; This hook only makes sure the default project folder exists. It never deletes
; user files on uninstall.

!macro NSIS_HOOK_POSTINSTALL
  CreateDirectory "$DOCUMENTS\Project"
!macroend
