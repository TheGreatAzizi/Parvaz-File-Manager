; SPDX-License-Identifier: GPL-3.0-or-later
; NSIS installer for the portable Windows folder produced by build-windows.sh.
; Build from the repository root:
;   makensis -DVERSION=0.2.1 packaging/windows/parvaz.nsi
; Installs per user into %LOCALAPPDATA%\Programs\Parvaz, no admin rights needed.

Unicode true
!include "MUI2.nsh"

!ifndef VERSION
  !define VERSION "0.2.1"
!endif
!define SRCDIR "..\..\dist\parvaz-${VERSION}-windows-x86_64"

Name "Parvaz ${VERSION}"
OutFile "..\..\dist\parvaz-${VERSION}-windows-x86_64-setup.exe"
InstallDir "$LOCALAPPDATA\Programs\Parvaz"
RequestExecutionLevel user

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

Section "Install"
  SetOutPath "$INSTDIR"
  File /r "${SRCDIR}\*.*"
  WriteUninstaller "$INSTDIR\uninstall.exe"
  CreateShortcut "$SMPROGRAMS\Parvaz.lnk" "$INSTDIR\parvaz.exe"
  CreateShortcut "$DESKTOP\Parvaz.lnk" "$INSTDIR\parvaz.exe"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Parvaz" "DisplayName" "Parvaz"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Parvaz" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Parvaz" "UninstallString" "$INSTDIR\uninstall.exe"
SectionEnd

Section "Uninstall"
  Delete "$SMPROGRAMS\Parvaz.lnk"
  Delete "$DESKTOP\Parvaz.lnk"
  DeleteRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\Parvaz"
  RMDir /r "$INSTDIR"
SectionEnd
