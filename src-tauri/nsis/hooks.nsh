; Use Tauri's built-in "Delete the application data" checkbox for the
; models and configs stored beside the executable. Updates always keep them.
!macro NSIS_HOOK_PREINSTALL
!macroend

!macro NSIS_HOOK_POSTINSTALL
!macroend

!macro NSIS_HOOK_PREUNINSTALL
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  ${If} $DeleteAppDataCheckboxState = 1
  ${AndIf} $UpdateMode <> 1
    RmDir /r "$INSTDIR\models"
    RmDir /r "$INSTDIR\configs"
    ; The template's first RMDir runs before this hook and cannot remove a
    ; non-empty directory. Remove the now-empty install folder as well.
    RMDir "$INSTDIR"
  ${EndIf}
!macroend

!macro NSIS_HOOK_PREFINISHPAGE
!macroend
