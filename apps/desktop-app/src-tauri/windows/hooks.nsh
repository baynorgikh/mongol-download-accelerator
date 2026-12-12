; Суулгасны дараа Chrome/Edge-д native messaging host бүртгэнэ, устгахын өмнө бүртгэлийг арилгана.
!macro NSIS_HOOK_POSTINSTALL
  ExecWait '"$INSTDIR\mda-native-host.exe" --install --app "$INSTDIR\mongol-download-accelerator.exe"'
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  ExecWait '"$INSTDIR\mda-native-host.exe" --uninstall'
!macroend
