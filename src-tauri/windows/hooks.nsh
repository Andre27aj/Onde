; Étapes ajoutées à l'installateur Windows d'Onde (NSIS, généré par Tauri).

!macro NSIS_HOOK_POSTINSTALL
  ; VB-CABLE est-il déjà là ?
  nsExec::ExecToStack `powershell.exe -NoProfile -Command "if (Get-CimInstance Win32_SoundDevice | Where-Object { $$_.Name -like '*VB-Audio Virtual Cable*' }) { exit 0 } else { exit 1 }"`
  Pop $0
  Pop $1
  ${If} $0 != "0"
    MessageBox MB_OK|MB_ICONINFORMATION "Onde va installer VB-CABLE, le pilote audio gratuit de VB-Audio qui lui permet de capter le son du PC.$\r$\n$\r$\nWindows va demander une autorisation : accepte-la." /SD IDOK
    ExecShellWait "runas" "powershell.exe" `-NoProfile -ExecutionPolicy Bypass -File "$INSTDIR\install-vbcable.ps1"` SW_HIDE
  ${EndIf}
!macroend
