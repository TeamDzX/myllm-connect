; MyLLM Connect - NSIS uninstall hooks (wired in tauri.conf.json > bundle.windows.nsis.installerHooks).
;
; Tauri's stock uninstaller removes the program files, shortcuts and the HKCU Run
; value, but (found 2026-12-04, v0.2.0 on Windows):
;   - its optional "Delete app data" step targets %APPDATA%\<bundle id>, while the
;     app keeps the access key + settings in %APPDATA%\MyLLM Connect, so the key
;     (a password) always survived uninstall;
;   - it never touches the `tailscale serve` handler, which would keep pointing the
;     tailnet at a loopback port with no key check in front of it.
; Upgrades must keep the access key, or every paired phone is unpaired:
;   - the in-app updater runs the old uninstaller with /UPDATE ($UpdateMode = 1);
;   - a downloaded installer's "uninstall before installing" choice runs it WITHOUT
;     /UPDATE, but in place: `uninstall.exe _?=<install dir>`, so $EXEDIR == $INSTDIR.
;     A user uninstall (Settings > Apps, or uninstall.exe itself) is re-launched by
;     NSIS from a %TEMP% copy, so there $EXEDIR != $INSTDIR. That difference is
;     what tells a real uninstall from an upgrade below.
; The serve handler is released in both cases: the app re-creates it on its next
; launch (the user's intent to share is kept in settings.json).

; The stock uninstaller deletes the HKCU Run value whenever it isn't run with
; /UPDATE, so a manual upgrade silently switched "Open at login" off. Remember the
; value here and restore it in POSTUNINSTALL when this is an upgrade.
Var MyllmLoginItem

!macro NSIS_HOOK_PREUNINSTALL
  ReadRegStr $MyllmLoginItem HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "${PRODUCTNAME}"
  ${If} $UpdateMode <> 1
    ; Remove our tailscale serve handler and login items while the exe still exists.
    ; Handled before the single-instance check, so a running copy doesn't block it.
    ExecWait '"$INSTDIR\${MAINBINARYNAME}.exe" --uninstall-cleanup'
  ${EndIf}
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  ; Only on a real uninstall (see the header): not for updates or upgrades.
  ${If} $UpdateMode <> 1
  ${AndIf} "$EXEDIR" != "$INSTDIR"
    SetShellVarContext current
    ; Give the WebView2 helper processes of a just-closed app a moment to let go.
    Sleep 1500
    RMDir /r "$APPDATA\MyLLM Connect"
    RMDir /r "$LOCALAPPDATA\${BUNDLEID}"
    RMDir /r "$APPDATA\${BUNDLEID}"
    DeleteRegKey HKCU "Software\Opticell Limited\MyLLM Connect"
    DeleteRegKey /ifempty HKCU "Software\Opticell Limited"
  ${ElseIf} $MyllmLoginItem != ""
    ; Upgrade: put "Open at login" back the way the user had it.
    WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "${PRODUCTNAME}" $MyllmLoginItem
  ${EndIf}
!macroend
