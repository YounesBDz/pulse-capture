!include "MUI2.nsh"

!ifndef VERSION
  !define VERSION "0.2.0"
!endif
!ifndef OUTFILE
  !define OUTFILE "..\release-artifacts\PulseCapture-0.2.0-Windows-x64-Setup.exe"
!endif

Name "Pulse Capture ${VERSION}"
OutFile "${OUTFILE}"
InstallDir "$LOCALAPPDATA\Programs\Pulse Capture"
InstallDirRegKey HKCU "Software\Pulse Capture" "InstallDir"
RequestExecutionLevel user
Unicode True
SetCompressor /SOLID lzma

!define MUI_ABORTWARNING
!define MUI_ICON "..\assets\brand\pulse-icon.ico"
!define MUI_UNICON "..\assets\brand\pulse-icon.ico"
!define MUI_FINISHPAGE_RUN "$INSTDIR\PulseCapture.exe"
!define MUI_FINISHPAGE_RUN_TEXT "Launch Pulse Capture"

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH

!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES

!insertmacro MUI_LANGUAGE "English"

Section "Pulse Capture" SecMain
  SetOutPath "$INSTDIR"
  File "/oname=PulseCapture.exe" "..\target\release\pulse-capture-native.exe"
  File "..\LICENSE-MIT"
  File "..\LICENSE-APACHE"

  WriteUninstaller "$INSTDIR\Uninstall.exe"

  CreateDirectory "$SMPROGRAMS\Pulse Capture"
  CreateShortcut "$SMPROGRAMS\Pulse Capture\Pulse Capture.lnk" "$INSTDIR\PulseCapture.exe" "" "$INSTDIR\PulseCapture.exe" 0
  CreateShortcut "$SMPROGRAMS\Pulse Capture\Uninstall Pulse Capture.lnk" "$INSTDIR\Uninstall.exe"
  CreateShortcut "$DESKTOP\Pulse Capture.lnk" "$INSTDIR\PulseCapture.exe" "" "$INSTDIR\PulseCapture.exe" 0

  WriteRegStr HKCU "Software\Pulse Capture" "InstallDir" "$INSTDIR"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\PulseCapture" "DisplayName" "Pulse Capture"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\PulseCapture" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\PulseCapture" "Publisher" "Pulse Capture Contributors"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\PulseCapture" "DisplayIcon" "$INSTDIR\PulseCapture.exe"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\PulseCapture" "UninstallString" "$\"$INSTDIR\Uninstall.exe$\""
  WriteRegDWORD HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\PulseCapture" "NoModify" 1
  WriteRegDWORD HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\PulseCapture" "NoRepair" 1
SectionEnd

Section "Uninstall"
  Delete "$INSTDIR\PulseCapture.exe"
  Delete "$INSTDIR\LICENSE-MIT"
  Delete "$INSTDIR\LICENSE-APACHE"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"

  Delete "$DESKTOP\Pulse Capture.lnk"
  Delete "$SMPROGRAMS\Pulse Capture\Pulse Capture.lnk"
  Delete "$SMPROGRAMS\Pulse Capture\Uninstall Pulse Capture.lnk"
  RMDir "$SMPROGRAMS\Pulse Capture"

  DeleteRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\PulseCapture"
  DeleteRegKey HKCU "Software\Pulse Capture"
SectionEnd
