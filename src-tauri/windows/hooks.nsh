; Auto-register per-user Explorer integration on install (no admin required).
; On uninstall, always remove all HKCU shell keys and Send To shortcut cleanly.
!macro NSIS_HOOK_POSTINSTALL
  WriteRegStr HKCU "Software\Classes\Directory\Background\shell\WarpPaste" "" "Paste with Warp"
  WriteRegStr HKCU "Software\Classes\Directory\Background\shell\WarpPaste" "Icon" "$INSTDIR\warp.exe,0"
  WriteRegStr HKCU "Software\Classes\Directory\Background\shell\WarpPaste\command" "" '"$INSTDIR\warp.exe" --paste-clipboard "%V"'

  WriteRegStr HKCU "Software\Classes\Directory\shell\WarpOpen" "" "Open in Warp"
  WriteRegStr HKCU "Software\Classes\Directory\shell\WarpOpen" "Icon" "$INSTDIR\warp.exe,0"
  WriteRegStr HKCU "Software\Classes\Directory\shell\WarpOpen\command" "" '"$INSTDIR\warp.exe" --source "%1"'

  WriteRegStr HKCU "Software\Classes\*\shell\WarpOpen" "" "Open in Warp"
  WriteRegStr HKCU "Software\Classes\*\shell\WarpOpen" "Icon" "$INSTDIR\warp.exe,0"
  WriteRegStr HKCU "Software\Classes\*\shell\WarpOpen\command" "" '"$INSTDIR\warp.exe" --source "%1"'

  CreateShortCut "$APPDATA\Microsoft\Windows\SendTo\Warp.lnk" "$INSTDIR\warp.exe" "--source" "$INSTDIR\warp.exe" 0
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  DeleteRegKey HKCU "Software\Classes\Directory\Background\shell\WarpPaste"
  DeleteRegKey HKCU "Software\Classes\Directory\shell\WarpOpen"
  DeleteRegKey HKCU "Software\Classes\*\shell\WarpOpen"
  Delete "$APPDATA\Microsoft\Windows\SendTo\Warp.lnk"
!macroend
