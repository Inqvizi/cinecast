; CineCast GPUI Desktop — NSIS Windows Installer
; Supports silent `/S` in-place upgrades triggered by the built-in 1-click updater.

!define APP_NAME "CineCast"
!define APP_VERSION "0.2.10"
!define APP_EXE "cinecast-desktop.exe"
!define INSTALL_DIR "$LOCALAPPDATA\Programs\CineCast"

Name "${APP_NAME} ${APP_VERSION}"
OutFile "..\release\CineCast-Setup.exe"
InstallDir "${INSTALL_DIR}"
InstallDirRegKey HKCU "Software\CineCast" "InstallDir"
RequestExecutionLevel user
SetCompressor /SOLID lzma

!include "MUI2.nsh"
!include "LogicLib.nsh"
!define MUI_ABORTWARNING
!define MUI_ICON "..\src-tauri\icons\icon.ico"
!define MUI_UNICON "..\src-tauri\icons\icon.ico"

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_RUN "$INSTDIR\${APP_EXE}"
!insertmacro MUI_PAGE_FINISH

!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

Section "CineCast" SecMain
  ; Close any running CineCast instance before overwriting files during upgrade.
  nsExec::Exec 'taskkill /F /IM ${APP_EXE}'
  Sleep 500

  SetOutPath "$INSTDIR"
  File "..\crates\cinecast-desktop\target\release\cinecast-desktop.exe"
  File "..\crates\cinecast-desktop\target\release\libmpv-2.dll"

  WriteRegStr HKCU "Software\CineCast" "InstallDir" "$INSTDIR"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\CineCast" "DisplayName" "${APP_NAME}"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\CineCast" "DisplayVersion" "${APP_VERSION}"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\CineCast" "Publisher" "CineCast"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\CineCast" "UninstallString" "$\"$INSTDIR\uninstall.exe$\""
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\CineCast" "DisplayIcon" "$INSTDIR\${APP_EXE}"
  WriteUninstaller "$INSTDIR\uninstall.exe"

  CreateDirectory "$SMPROGRAMS\${APP_NAME}"
  CreateShortCut "$SMPROGRAMS\${APP_NAME}\${APP_NAME}.lnk" "$INSTDIR\${APP_EXE}"
  CreateShortCut "$SMPROGRAMS\${APP_NAME}\Uninstall ${APP_NAME}.lnk" "$INSTDIR\uninstall.exe"
  CreateShortCut "$DESKTOP\${APP_NAME}.lnk" "$INSTDIR\${APP_EXE}"

  ; Automatically relaunch CineCast after a silent (/S) 1-click auto-update.
  ${If} ${Silent}
    Exec '"$INSTDIR\${APP_EXE}"'
  ${EndIf}
SectionEnd

Section "Uninstall"
  nsExec::Exec 'taskkill /F /IM ${APP_EXE}'
  Sleep 300
  Delete "$INSTDIR\cinecast-desktop.exe"
  Delete "$INSTDIR\libmpv-2.dll"
  Delete "$INSTDIR\uninstall.exe"
  RMDir /r "$INSTDIR\bin"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\${APP_NAME}\${APP_NAME}.lnk"
  Delete "$SMPROGRAMS\${APP_NAME}\Uninstall ${APP_NAME}.lnk"
  RMDir "$SMPROGRAMS\${APP_NAME}"
  Delete "$DESKTOP\${APP_NAME}.lnk"
  DeleteRegKey HKCU "Software\CineCast"
  DeleteRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\CineCast"
SectionEnd
