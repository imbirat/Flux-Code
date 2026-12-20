; Flux Code NSIS installer hooks.
;
; The bundled Tauri NSIS template already offers an optional desktop shortcut
; on the finish page, writes the Start menu entry and registers the uninstaller.
; This hook sets the final-page launch label and makes sure the default project
; folder exists. It never deletes user files.

; Final installer page: "Launch Flux Code" checkbox (checked by default).
!define MUI_FINISHPAGE_RUN_TEXT "Launch Flux Code"

Var FluxDocumentsDir

!macro NSIS_HOOK_POSTINSTALL
  ; Resolve the real Windows Documents known folder (so OneDrive-redirected
  ; Documents work) and create the empty fluxprojects folder only when missing.
  ; CreateDirectory leaves an existing folder and all of its files untouched.
  GetKnownFolderPath $FluxDocumentsDir {FDD39AD0-238F-46AF-ADB4-6C85480369C7}
  StrCmp $FluxDocumentsDir "" 0 +2
    StrCpy $FluxDocumentsDir "$DOCUMENTS"
  CreateDirectory "$FluxDocumentsDir\fluxprojects"
!macroend
