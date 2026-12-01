Unicode true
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
  CreateShortcut "$SMPROGRAMS\OpenWhispr.lnk" "$INSTDIR\OpenWhispr.exe"
  WriteRegStr HKCU "Software\OpenWhisprRust" "InstallDir" "$INSTDIR"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\OpenWhisprRust" "DisplayName" "OpenWhispr"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\OpenWhisprRust" "UninstallString" '"$INSTDIR\GoCaiDat.exe"'
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\OpenWhisprRust" "DisplayIcon" "$INSTDIR\OpenWhispr.exe"
  WriteRegDWORD HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\OpenWhisprRust" "NoModify" 1
  WriteRegDWORD HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\OpenWhisprRust" "NoRepair" 1
SectionEnd

Section "Uninstall"
  SetShellVarContext current
  Delete "$SMPROGRAMS\OpenWhispr.lnk"
  Delete "$INSTDIR\OpenWhispr.exe"
  Delete "$INSTDIR\LICENSE"
  Delete "$INSTDIR\NotoSans-LICENSE.txt"
  Delete "$INSTDIR\GoCaiDat.exe"
  RMDir "$INSTDIR"
  DeleteRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\OpenWhisprRust"
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "OpenWhisprRust"
  DeleteRegKey HKCU "Software\OpenWhisprRust"
SectionEnd
