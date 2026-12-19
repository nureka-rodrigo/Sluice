; Steps the installer runs around Tauri's own. This file is included near the
; top of the generated script, before the wizard pages.
;
; The service is only ever installed, stopped and removed through the
; sluiced.exe that is installed next to the app. Every command line below is a
; fixed string with the install folder in quotes, so nothing the user types
; reaches a command line.

Var SluiceFolderSafe

; Sets $SluiceFolderSafe to 1 when $INSTDIR is inside Program Files, after
; resolving any ".." parts, and to 0 otherwise. The service runs with full
; system rights, so whoever can replace its exe owns the machine. Only
; administrators can write inside Program Files.
Function SluiceCheckFolder
  Push $0
  Push $1
  Push $2
  System::Call 'kernel32::GetFullPathNameW(w "$INSTDIR", i ${NSIS_MAX_STRLEN}, w .r1, p 0) i .r0'
  ${If} $0 = 0
    StrCpy $1 "$INSTDIR"
  ${EndIf}
  StrLen $2 "$PROGRAMFILES64\"
  StrCpy $0 $1 $2
  ${If} $0 == "$PROGRAMFILES64\"
    StrCpy $SluiceFolderSafe 1
  ${Else}
    StrCpy $SluiceFolderSafe 0
  ${EndIf}
  Pop $2
  Pop $1
  Pop $0
FunctionEnd

; The folder page: Next stays off while the folder is outside Program Files.
Function .onVerifyInstDir
  Call SluiceCheckFolder
  ${If} $SluiceFolderSafe <> 1
    Abort
  ${EndIf}
FunctionEnd

!define MUI_WELCOMEPAGE_TEXT "Sluice needs administrator rights once. It installs a small background service that can see which app is using the network. The Sluice window itself never runs as administrator.$\r$\n$\r$\nClick Next to continue."

!define MUI_DIRECTORYPAGE_TEXT_TOP "Sluice must be installed in Program Files. Its background service runs with full system rights, so only administrators may change the folder it runs from."

!macro NSIS_HOOK_PREINSTALL
  ; The folder page checks this too, but a silent install never shows it.
  Call SluiceCheckFolder
  ${If} $SluiceFolderSafe <> 1
    ${If} ${Silent}
      !insertmacro WriteErrorToConsole "Sluice must be installed in Program Files. Its background service runs with full system rights, so only administrators may change the folder it runs from.$\r$\n"
    ${Else}
      MessageBox MB_OK|MB_ICONSTOP "Sluice must be installed in Program Files. Its background service runs with full system rights, so only administrators may change the folder it runs from."
    ${EndIf}
    ; SetOutPath has already made the folder. It is empty, so this removes it.
    SetOutPath $TEMP
    RMDir "$INSTDIR"
    Abort
  ${EndIf}

  ; An upgrade: the running service locks sluiced.exe, so stop it first. This
  ; fails harmlessly when there is no service yet, so its result is ignored.
  ${If} ${FileExists} "$INSTDIR\sluiced.exe"
    nsExec::ExecToLog '"$INSTDIR\sluiced.exe" stop'
    Pop $0
  ${EndIf}
!macroend

!macro NSIS_HOOK_POSTINSTALL
  ; Registers the service (automatic start, restart on failure) and starts it.
  ; The exe is already in Program Files, so it is set up in place.
  nsExec::ExecToLog '"$INSTDIR\sluiced.exe" setup'
  Pop $0
  ${If} $0 != 0
    ; The files stay, so the Set up button in the app can finish the job.
    SetErrorLevel 3
    ${If} ${Silent}
      !insertmacro WriteErrorToConsole "Sluice could not set up its background service (code $0). Open an administrator terminal in the install folder and run sluiced setup to see why.$\r$\n"
    ${Else}
      MessageBox MB_OK|MB_ICONEXCLAMATION "Sluice could not set up its background service (code $0). Open an administrator terminal in the install folder and run sluiced setup to see why. You can also open Sluice and press Set up."
    ${EndIf}
  ${EndIf}
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  ; Stop the service so its exe can be deleted. Fails harmlessly if it is not running.
  nsExec::ExecToLog '"$INSTDIR\sluiced.exe" stop'
  Pop $0
  ; $UpdateMode is set only by the Tauri updater, which wants the service left alone.
  ${If} $UpdateMode <> 1
    ; The history box is unticked by default. A silent uninstall keeps history
    ; unless it was given /DELETEAPPDATA.
    ${If} $DeleteAppDataCheckboxState = 1
      nsExec::ExecToLog '"$INSTDIR\sluiced.exe" uninstall --purge-data'
    ${Else}
      nsExec::ExecToLog '"$INSTDIR\sluiced.exe" uninstall'
    ${EndIf}
    Pop $0
    ${If} $0 != 0
      ; The files are still removed, so this only says what is left behind.
      ${If} ${Silent}
        !insertmacro WriteErrorToConsole "Sluice could not remove its background service (code $0). Run sluiced uninstall from an administrator terminal.$\r$\n"
      ${Else}
        MessageBox MB_OK|MB_ICONEXCLAMATION "Sluice could not remove its background service (code $0). Run sluiced uninstall from an administrator terminal."
      ${EndIf}
    ${EndIf}
  ${EndIf}
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
!macroend
