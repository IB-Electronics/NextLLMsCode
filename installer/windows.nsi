Unicode true
RequestExecutionLevel user
ManifestDPIAware true
SetCompressor /SOLID lzma
!include "MUI2.nsh"
!include "FileFunc.nsh"
!include "WordFunc.nsh"
!ifndef PRODUCT
!define PRODUCT "NextLLMs Code"
!endif
!define UNINSTALL "Software\Microsoft\Windows\CurrentVersion\Uninstall\${PRODUCT}"
!define BIN "nextllms-code.exe"
!define MUI_ICON "..\src-tauri\icons\icon.ico"
!define MUI_UNICON "..\src-tauri\icons\icon.ico"
Name "${PRODUCT}"
OutFile "${OUTPUT}"
VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "${PRODUCT}"
VIAddVersionKey "FileDescription" "${PRODUCT} Setup"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "LegalCopyright" "NextLLMs"
InstallDir "$LOCALAPPDATA\Programs\${PRODUCT}"
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_RUN "$INSTDIR\${BIN}"
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"
!insertmacro MUI_LANGUAGE "German"
!insertmacro MUI_LANGUAGE "Turkish"
LangString Busy ${LANG_ENGLISH} "Please quit ${PRODUCT} from the system tray and retry."
LangString Busy ${LANG_GERMAN} "Bitte ${PRODUCT} im Infobereich beenden und erneut versuchen."
LangString Busy ${LANG_TURKISH} "Lütfen ${PRODUCT} uygulamasını sistem tepsisinden kapatıp tekrar deneyin."
Var IsUpdate
!macro EnsureAvailable
  ; An active tray process may have unsaved edits. Never terminate it.
  !ifndef ISOLATED_TEST
    checkRunning:
    System::Call 'kernel32::OpenEventW(i 0x00100000, i 0, w "Local\de.nextllms.code.native.open") p.r4'
    ${If} $4 P<> 0
      System::Call 'kernel32::CloseHandle(p r4)'
      MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "$(Busy)" /SD IDCANCEL IDRETRY checkRunning
      SetErrorLevel 2
      Abort
    ${EndIf}
  !endif
  System::Call 'kernel32::CreateMutexW(p 0, i 0, w "Local\${PRODUCT}.setup") p.r4 ?e'
  Pop $5
  ${If} $5 == 183
  ${OrIf} $4 P= 0
    SetErrorLevel 2
    Abort
  ${EndIf}
!macroend
Function .onInit
  SetRegView 64
  ${GetParameters} $0
  ClearErrors
  ${GetOptions} $0 "/UPDATE" $1
  ${IfNot} ${Errors}
    StrCpy $IsUpdate 1
    ClearErrors
    ${GetOptions} $0 "/WAITPID=" $1
    ${IfNot} ${Errors}
      System::Call 'kernel32::OpenProcess(i 0x00100000, i 0, i r1) p.r2'
      ${If} $2 P<> 0
        System::Call 'kernel32::WaitForSingleObject(p r2, i 30000) i.r3'
        System::Call 'kernel32::CloseHandle(p r2)'
        ${If} $3 != 0
          SetErrorLevel 2
          Abort
        ${EndIf}
      ${EndIf}
    ${EndIf}
  ${EndIf}
  ReadRegStr $0 HKCU "${UNINSTALL}" "DisplayVersion"
  ; Pre-0.5 clients replace their portable EXE with this exact setup.
  ; On the first run show the installer. On later launches, old shortcuts
  ; should start the installed program. Never launch paths from the registry.
  ${If} $IsUpdate != 1
  ${AndIf} $0 != ""
  ${AndIf} $EXEFILE != "NextLLMs-Code-${VERSION}-Setup.exe"
    IfSilent normalSetup
    IfFileExists "$LOCALAPPDATA\Programs\${PRODUCT}\${BIN}" 0 normalSetup
    ${VersionCompare} "$0" "${VERSION}" $1
    ${If} $1 != 2
      !ifdef ISOLATED_TEST
        ExecWait '"$LOCALAPPDATA\Programs\${PRODUCT}\${BIN}" --installation-check' $0
        SetErrorLevel $0
      !else
        Exec '"$LOCALAPPDATA\Programs\${PRODUCT}\${BIN}"'
      !endif
      Quit
    ${EndIf}
  ${EndIf}
  normalSetup:
  !insertmacro EnsureAvailable
  ${VersionCompare} "$0" "${VERSION}" $1
  ${If} $1 == 1
    MessageBox MB_ICONSTOP "${PRODUCT} $0 > ${VERSION}" /SD IDOK
    SetErrorLevel 3
    Abort
  ${EndIf}
FunctionEnd
Section
  SetShellVarContext current
  SetOutPath "$INSTDIR"
  SetOverwrite on
  File /oname=nextllms-code.setup "${BINARY}"
  WriteUninstaller "$INSTDIR\Uninstaller.setup"
  StrCpy $2 0
  retry:
  ClearErrors
  IfFileExists "$INSTDIR\${BIN}" 0 replace
  Delete "$INSTDIR\nextllms-code.previous"
  Rename "$INSTDIR\${BIN}" "$INSTDIR\nextllms-code.previous"
  IfErrors wait replace
  wait:
  IntOp $2 $2 + 1
  IntCmp $2 50 busy sleep busy
  sleep:
  Sleep 200
  Goto retry
  busy:
  MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "$(Busy)" /SD IDCANCEL IDRETRY retry
  Goto failed
  replace:
  ClearErrors
  Rename "$INSTDIR\nextllms-code.setup" "$INSTDIR\${BIN}"
  IfErrors rollback
  Delete "$INSTDIR\Uninstaller.previous"
  IfFileExists "$INSTDIR\Uninstaller.exe" 0 writeUn
  Rename "$INSTDIR\Uninstaller.exe" "$INSTDIR\Uninstaller.previous"
  IfErrors undo
  writeUn:
  ClearErrors
  Rename "$INSTDIR\Uninstaller.setup" "$INSTDIR\Uninstaller.exe"
  IfErrors undo
  WriteRegStr HKCU "${UNINSTALL}" "DisplayName" "${PRODUCT}"
  WriteRegStr HKCU "${UNINSTALL}" "DisplayIcon" "$INSTDIR\${BIN}"
  WriteRegStr HKCU "${UNINSTALL}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTALL}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINSTALL}" "Publisher" "NextLLMs"
  WriteRegStr HKCU "${UNINSTALL}" "UninstallString" '"$INSTDIR\Uninstaller.exe"'
  WriteRegStr HKCU "${UNINSTALL}" "QuietUninstallString" '"$INSTDIR\Uninstaller.exe" /S'
  WriteRegDWORD HKCU "${UNINSTALL}" "NoRepair" 1
  WriteRegDWORD HKCU "${UNINSTALL}" "NoModify" 1
  CreateShortcut "$SMPROGRAMS\${PRODUCT}.lnk" "$INSTDIR\${BIN}"
  ReadRegStr $0 HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "${PRODUCT}"
  ${If} $0 != ""
    WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "${PRODUCT}" '"$INSTDIR\${BIN}"'
  ${EndIf}
  Delete "$INSTDIR\nextllms-code.previous"
  Delete "$INSTDIR\Uninstaller.previous"
  ${If} $IsUpdate == 1
    !ifdef ISOLATED_TEST
    ExecWait '"$INSTDIR\${BIN}" --installation-check' $0
    SetErrorLevel $0
    !else
    Exec '"$INSTDIR\${BIN}"'
    !endif
  ${EndIf}
  Goto done
  undo:
  Delete "$INSTDIR\${BIN}"
  Rename "$INSTDIR\Uninstaller.previous" "$INSTDIR\Uninstaller.exe"
  rollback:
  Rename "$INSTDIR\nextllms-code.previous" "$INSTDIR\${BIN}"
  failed:
  Delete "$INSTDIR\nextllms-code.setup"
  Delete "$INSTDIR\Uninstaller.setup"
  SetErrorLevel 2
  Abort
  done:
SectionEnd
Section "Uninstall"
  !insertmacro EnsureAvailable
  SetRegView 64
  SetShellVarContext current
  retryUn:
  ClearErrors
  Delete "$INSTDIR\${BIN}"
  IfErrors 0 remove
  MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "$(Busy)" /SD IDCANCEL IDRETRY retryUn
  SetErrorLevel 2
  Abort
  remove:
  Delete "$SMPROGRAMS\${PRODUCT}.lnk"
  DeleteRegKey HKCU "${UNINSTALL}"
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "${PRODUCT}"
  Delete "$INSTDIR\Uninstaller.exe"
  RMDir "$INSTDIR"
SectionEnd
