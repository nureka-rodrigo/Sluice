; Steps the installer runs around Tauri's own. This file is included near the
; top of the generated script, before the wizard pages.
;
; The service is only ever installed, stopped and removed through the
; sluiced.exe that is installed next to the app. Every command line below is a
; fixed string with the install folder in quotes, so nothing the user types
; reaches a command line.

Var SluiceFolderSafe
; The sign-in entry as it was before an interactive upgrade ran the old uninstaller.
Var SluiceRunValue

; Waits up to 20 seconds until sluiced.exe can be written to. A stopped or
; removed service reports its state a moment before its process has really
; let go of the exe, and replacing or deleting a locked file fails. The
; uninstaller needs its own copy, named with the un. prefix.
!macro SluiceWaitFunction PREFIX
  Function ${PREFIX}SluiceWaitForSluiced
    Push $0
    Push $1
    StrCpy $0 0
    ${Do}
      ${IfNot} ${FileExists} "$INSTDIR\sluiced.exe"
        ${Break}
      ${EndIf}
      ClearErrors
      FileOpen $1 "$INSTDIR\sluiced.exe" a
      ${IfNot} ${Errors}
        FileClose $1
        ${Break}
      ${EndIf}
      IntOp $0 $0 + 1
      ${If} $0 >= 40
        ${Break}
      ${EndIf}
      Sleep 500
    ${Loop}
    Pop $1
    Pop $0
  FunctionEnd
!macroend
!insertmacro SluiceWaitFunction ""
!insertmacro SluiceWaitFunction "un."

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

  ; The app runs in the tray most of the time. Ask to close it before the
  ; service is touched, so Cancel leaves everything as it was. Tauri's own
  ; check, which comes after this, then finds nothing running.
  !insertmacro CheckIfAppIsRunning "$INSTDIR\${MAINBINARYNAME}.exe" "${PRODUCTNAME}"

  ; An upgrade: the running service locks sluiced.exe, so stop it first. This
  ; fails harmlessly when there is no service yet, so its result is ignored.
  ${If} ${FileExists} "$INSTDIR\sluiced.exe"
    nsExec::ExecToLog '"$INSTDIR\sluiced.exe" stop'
    Pop $0
    Call SluiceWaitForSluiced
  ${EndIf}
!macroend

!macro NSIS_HOOK_POSTINSTALL
  ; Explorer remembers an app's taskbar icon by where the app is, so after an
  ; upgrade that changes the icon it goes on drawing the old one. This is
  ; SHCNE_ASSOCCHANGED with SHCNF_FLUSH, which makes it read icons again.
  ; Naming only the changed files (SHCNE_UPDATEITEM) is not enough.
  System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0x1000, p 0, p 0)'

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

  ; An interactive upgrade that ran the old uninstaller lost the sign-in entry,
  ; because Tauri's uninstaller deletes it. Put it back if it was there.
  ${If} $SluiceRunValue != ""
    ReadRegStr $0 HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "Sluice"
    ${If} $0 == ""
      WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "Sluice" "$SluiceRunValue"
    ${EndIf}
  ${EndIf}
!macroend

; Runs once when the wizard opens, before the reinstall page. This macro is
; inserted at the top level just before the finish page, after the version is
; defined, and the GUI-init define it sets is read when the language is added.
!macro NSIS_HOOK_PREFINISHPAGE
  !define MUI_CUSTOMFUNCTION_GUIINIT SluiceGuiInit
  Function SluiceGuiInit
    ; Refuse a downgrade here too. Tauri refuses it for silent installs only,
    ; and the default choice on the reinstall page would uninstall the newer
    ; version and then install one that cannot read its history.
    ReadRegStr $0 SHCTX "${UNINSTKEY}" "DisplayVersion"
    ${If} $0 != ""
      nsis_tauri_utils::SemverCompare "${VERSION}" $0
      Pop $1
      ${If} $1 = -1
        MessageBox MB_OK|MB_ICONSTOP "A newer version of Sluice ($0) is already installed and this setup is version ${VERSION}. An older version can leave Sluice unable to read its history, so this setup will not continue. Download the latest setup instead."
        SetErrorLevel 2
        Quit
      ${EndIf}
    ${EndIf}
    ; Remember the sign-in entry. Uninstalling the old version removes it.
    ReadRegStr $SluiceRunValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "Sluice"
  FunctionEnd
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  ; As above: Cancel must leave the service installed and running.
  !insertmacro CheckIfAppIsRunning "$INSTDIR\${MAINBINARYNAME}.exe" "${PRODUCTNAME}"

  ; Stop the service so its exe can be deleted. Fails harmlessly if it is not running.
  nsExec::ExecToLog '"$INSTDIR\sluiced.exe" stop'
  Pop $0
  Call un.SluiceWaitForSluiced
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
        !insertmacro WriteErrorToConsole "Sluice could not remove its background service (code $0). Run sluiced uninstall from an administrator terminal. If the network stays cut off, remove the two Sluice lockdown rules in Windows Firewall.$\r$\n"
      ${Else}
        MessageBox MB_OK|MB_ICONEXCLAMATION "Sluice could not remove its background service (code $0). Run sluiced uninstall from an administrator terminal. If the network stays cut off, remove the two Sluice lockdown rules in Windows Firewall."
      ${EndIf}
    ${EndIf}
    Call un.SluiceWaitForSluiced
  ${EndIf}
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
!macroend
