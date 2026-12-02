Unicode true
SetFont "Segoe UI" 9
RequestExecutionLevel user
Name "OpenWhispr"
InstallDir "$LOCALAPPDATA\Programs\OpenWhispr"
InstallDirRegKey HKCU "Software\OpenWhisprRust" "InstallDir"
SetCompressor /SOLID lzma

!ifndef EXE
  !define EXE "..\target\release\openwhispr.exe"
!endif
!ifndef OUTPUT
  !define OUTPUT "..\OpenWhispr-CaiDat.exe"
!endif
OutFile "${OUTPUT}"

!include "MUI2.nsh"
!define MUI_ICON "..\assets\icon.ico"
!define MUI_UNICON "..\assets\icon.ico"
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_RUN
!define MUI_FINISHPAGE_RUN_TEXT "Mở OpenWhispr"
!define MUI_FINISHPAGE_RUN_FUNCTION LaunchOpenWhispr
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "Vietnamese"

Section "OpenWhispr"
  SetShellVarContext current
  SetOutPath "$INSTDIR"
  File /oname=OpenWhispr.exe "${EXE}"
  File "..\LICENSE"
  File "..\assets\NotoSans-LICENSE.txt"
  WriteUninstaller "$INSTDIR\GoCaiDat.exe"

  ClearErrors
  CreateDirectory "$SMPROGRAMS\OpenWhispr"
  CreateShortcut "$SMPROGRAMS\OpenWhispr\OpenWhispr.lnk" "$INSTDIR\OpenWhispr.exe" "--show-settings" "$INSTDIR\OpenWhispr.exe" 0
  IfErrors 0 start_menu_created
    DetailPrint "Không tạo được lối tắt OpenWhispr trong menu Start."
    MessageBox MB_OK|MB_ICONEXCLAMATION "Không tạo được lối tắt trong menu Start. Bạn có thể mở ứng dụng tại $INSTDIR\OpenWhispr.exe." /SD IDOK
    Goto start_menu_done
  start_menu_created:
    System::Call 'shell32::SHChangeNotify(i 0x1000, i 5, w "$SMPROGRAMS", p 0)'
  start_menu_done:
  WriteRegStr HKCU "Software\OpenWhisprRust" "InstallDir" "$INSTDIR"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\OpenWhisprRust" "DisplayName" "OpenWhispr"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\OpenWhisprRust" "UninstallString" '"$INSTDIR\GoCaiDat.exe"'
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\OpenWhisprRust" "DisplayIcon" "$INSTDIR\OpenWhispr.exe"
  WriteRegDWORD HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\OpenWhisprRust" "NoModify" 1
  WriteRegDWORD HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\OpenWhisprRust" "NoRepair" 1
SectionEnd

Function LaunchOpenWhispr
  SetOutPath "$INSTDIR"
  ClearErrors
  Exec "$\"$INSTDIR\OpenWhispr.exe$\" --show-settings"
  IfErrors 0 done
    MessageBox MB_OK|MB_ICONEXCLAMATION "Không mở được OpenWhispr. Hãy thử mở từ menu Start."
  done:
FunctionEnd

Section "Uninstall"
  SetShellVarContext current
  Delete "$SMPROGRAMS\OpenWhispr\OpenWhispr.lnk"
  RMDir "$SMPROGRAMS\OpenWhispr"
  Delete "$SMPROGRAMS\OpenWhispr.lnk"
  System::Call 'shell32::SHChangeNotify(i 0x1000, i 5, w "$SMPROGRAMS", p 0)'
  Delete "$INSTDIR\OpenWhispr.exe"
  Delete "$INSTDIR\LICENSE"
  Delete "$INSTDIR\NotoSans-LICENSE.txt"
  Delete "$INSTDIR\GoCaiDat.exe"
  RMDir "$INSTDIR"
  DeleteRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\OpenWhisprRust"
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "OpenWhisprRust"
  DeleteRegKey HKCU "Software\OpenWhisprRust"
SectionEnd
