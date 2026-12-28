; SY.CORE Z-16 for Windows: standalone app, VST3 and CLAP, each optional.
; Built by build-windows.ps1:  makensis /DVERSION=x.y.z /DOUT=<setup.exe> windows.nsi
; /DUNINST_OUT=<file> also writes the uninstaller there, to be signed; /DUNINST_IN=<file> puts that one
; in the setup, instead of a new one that would have no signature.
; /DTEST_ROOT=<folder> makes a test setup: no administrator, everything under that folder.

Unicode true
!include MUI2.nsh
!include LogicLib.nsh
!include x64.nsh
!include Sections.nsh

!define PRODUCT "SY.CORE Z-16"
!define EXE "SYCORE-Z16.exe"
!define ROOT ".."

Name "${PRODUCT} ${VERSION}"
OutFile "${OUT}"
!ifdef UNINST_OUT
  !uninstfinalize 'cmd /c copy /y "%1" "${UNINST_OUT}"' = 0
!endif
SetCompressor /SOLID lzma
BrandingText "SY.CORE Audio Instruments"
VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "${PRODUCT}"
VIAddVersionKey "CompanyName" "SY.CORE Audio Instruments"
VIAddVersionKey "FileDescription" "${PRODUCT} Setup"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "LegalCopyright" "Copyright (C) 2026 Antonio Nardone - GNU GPL v3 or later"

!ifdef TEST_ROOT
  RequestExecutionLevel user
  InstallDir "${TEST_ROOT}\app"
  !define HIVE HKCU
  !define UNINST "Software\SYCORE-Z16-setup-test"
  !define VST3DIR "${TEST_ROOT}\VST3"
  !define CLAPDIR "${TEST_ROOT}\CLAP"
  !define MENU "${TEST_ROOT}\menu"
!else
  RequestExecutionLevel admin
  InstallDir "$PROGRAMFILES64\${PRODUCT}"
  !define HIVE HKLM
  !define UNINST "Software\Microsoft\Windows\CurrentVersion\Uninstall\SYCORE-Z16"
  !define VST3DIR "$COMMONFILES64\VST3"
  !define CLAPDIR "$COMMONFILES64\CLAP"
  !define MENU "$SMPROGRAMS"
!endif

!define MUI_ICON "${ROOT}\src-tauri\icons\icon.ico"
!define MUI_UNICON "${ROOT}\src-tauri\icons\icon.ico"
!define MUI_ABORTWARNING
!define MUI_COMPONENTSPAGE_SMALLDESC
!define MUI_FINISHPAGE_TEXT "$(FINISH)"

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_COMPONENTS
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"
!insertmacro MUI_LANGUAGE "Italian"

LangString FINISH ${LANG_ENGLISH} "${PRODUCT} is installed.$\r$\n$\r$\nPlugins: rescan them in your DAW if they don't appear."
LangString FINISH ${LANG_ITALIAN} "${PRODUCT} è installato.$\r$\n$\r$\nPlugin: se non compaiono, ripeti la scansione nella DAW."
LangString D_APP ${LANG_ENGLISH} "The standalone application, with the factory sounds pack."
LangString D_APP ${LANG_ITALIAN} "L'applicazione standalone, con il pack di suoni di fabbrica."
LangString D_VST3 ${LANG_ENGLISH} "The instrument for VST3 hosts (Ableton Live, Cubase, Studio One, FL Studio...)."
LangString D_VST3 ${LANG_ITALIAN} "Lo strumento per le DAW VST3 (Ableton Live, Cubase, Studio One, FL Studio...)."
LangString D_CLAP ${LANG_ENGLISH} "The instrument for CLAP hosts (Bitwig Studio, REAPER...)."
LangString D_CLAP ${LANG_ITALIAN} "Lo strumento per le DAW CLAP (Bitwig Studio, REAPER...)."
LangString NOT64 ${LANG_ENGLISH} "${PRODUCT} needs 64-bit Windows 10 or later."
LangString NOT64 ${LANG_ITALIAN} "${PRODUCT} richiede Windows 10 a 64 bit o successivo."
LangString NONE ${LANG_ENGLISH} "Choose at least one component."
LangString NONE ${LANG_ITALIAN} "Scegli almeno un componente."
LangString IN_USE ${LANG_ENGLISH} "Close ${PRODUCT} and the DAWs that use it, then press Retry."
LangString IN_USE ${LANG_ITALIAN} "Chiudi ${PRODUCT} e le DAW che lo usano, poi premi Riprova."
LangString OLD ${LANG_ENGLISH} "An earlier version of ${PRODUCT} is installed for this user. Remove it? Your sounds and settings stay."
LangString OLD ${LANG_ITALIAN} "Per questo utente è installata una versione precedente di ${PRODUCT}. Rimuoverla? Suoni e impostazioni restano."
LangString WV2 ${LANG_ENGLISH} "Microsoft WebView2, needed by the interface, could not be installed. Get it from https://developer.microsoft.com/microsoft-edge/webview2"
LangString WV2 ${LANG_ITALIAN} "Non è stato possibile installare Microsoft WebView2, necessario per l'interfaccia. Scaricalo da https://developer.microsoft.com/microsoft-edge/webview2"

; Waits until a file that is about to be replaced or deleted is free.
!macro WAIT_FREE UN
Function ${UN}WaitFree
  Exch $0
  Push $1
  ${If} ${FileExists} "$0"
    retry:
    ClearErrors
    FileOpen $1 "$0" a
    ${If} ${Errors}
      MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "$(IN_USE)" /SD IDCANCEL IDRETRY retry
      SetErrorLevel 2
      Abort
    ${EndIf}
    FileClose $1
  ${EndIf}
  Pop $1
  Pop $0
FunctionEnd
!macroend
!insertmacro WAIT_FREE ""
!insertmacro WAIT_FREE "un."

!define VST3BIN "${VST3DIR}\${PRODUCT}.vst3\Contents\x86_64-win\${PRODUCT}.vst3"

Section "-Common"
  SetRegView 64
  SetOutPath "$INSTDIR"
  File "/oname=LICENSE.txt" "${ROOT}\LICENSE"
  File "${ROOT}\THIRD-PARTY-NOTICES.txt"
  !ifdef UNINST_IN
    File "/oname=uninstall.exe" "${UNINST_IN}"
  !else
    WriteUninstaller "$INSTDIR\uninstall.exe"
  !endif
  WriteRegStr ${HIVE} "${UNINST}" "DisplayName" "${PRODUCT}"
  WriteRegStr ${HIVE} "${UNINST}" "DisplayVersion" "${VERSION}"
  WriteRegStr ${HIVE} "${UNINST}" "Publisher" "SY.CORE Audio Instruments"
  WriteRegStr ${HIVE} "${UNINST}" "DisplayIcon" "$INSTDIR\uninstall.exe"
  WriteRegStr ${HIVE} "${UNINST}" "InstallLocation" "$INSTDIR"
  WriteRegStr ${HIVE} "${UNINST}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr ${HIVE} "${UNINST}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  WriteRegDWORD ${HIVE} "${UNINST}" "NoModify" 1
  WriteRegDWORD ${HIVE} "${UNINST}" "NoRepair" 1
SectionEnd

Section "Standalone" SEC_APP
  Push "$INSTDIR\${EXE}"
  Call WaitFree
  SetOutPath "$INSTDIR"
  File "/oname=${EXE}" "${ROOT}\src-tauri\target\release\sycore-z16.exe"
  SetOutPath "$INSTDIR\Factory Sounds"
  File "${ROOT}\packs\*.z16"
  SetOutPath "$INSTDIR"
  CreateDirectory "${MENU}"
  CreateShortcut "${MENU}\${PRODUCT}.lnk" "$INSTDIR\${EXE}"
SectionEnd

Section "VST3" SEC_VST3
  Push "${VST3BIN}"
  Call WaitFree
  SetOutPath "${VST3DIR}"
  File /r "${ROOT}\plugin\target\bundled\${PRODUCT}.vst3"
  WriteRegDWORD ${HIVE} "${UNINST}" "HasVST3" 1
SectionEnd

Section "CLAP" SEC_CLAP
  Push "${CLAPDIR}\${PRODUCT}.clap"
  Call WaitFree
  SetOutPath "${CLAPDIR}"
  File "${ROOT}\plugin\target\bundled\${PRODUCT}.clap"
  WriteRegDWORD ${HIVE} "${UNINST}" "HasCLAP" 1
SectionEnd

Section "-WebView2"
  ; part of Windows 11 and of updated Windows 10
  !define WV2KEY "Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}"
  ReadRegStr $0 HKLM "SOFTWARE\WOW6432Node\${WV2KEY}" "pv"
  ${If} $0 == ""
    ReadRegStr $0 HKCU "Software\${WV2KEY}" "pv"
  ${EndIf}
  ${If} $0 == ""
  ${OrIf} $0 == "0.0.0.0"
    DetailPrint "Microsoft WebView2..."
    InitPluginsDir
    nsExec::ExecToLog `powershell -NoProfile -ExecutionPolicy Bypass -Command "[Net.ServicePointManager]::SecurityProtocol = 'Tls12'; Invoke-WebRequest -UseBasicParsing 'https://go.microsoft.com/fwlink/p/?LinkId=2124703' -OutFile '$PLUGINSDIR\wv2.exe'"`
    Pop $0
    StrCpy $1 1
    ${If} ${FileExists} "$PLUGINSDIR\wv2.exe"
      ExecWait '"$PLUGINSDIR\wv2.exe" /silent /install' $1
    ${EndIf}
    ${If} $1 != 0
      MessageBox MB_OK|MB_ICONEXCLAMATION "$(WV2)" /SD IDOK
    ${EndIf}
  ${EndIf}
SectionEnd

!insertmacro MUI_FUNCTION_DESCRIPTION_BEGIN
  !insertmacro MUI_DESCRIPTION_TEXT ${SEC_APP} "$(D_APP)"
  !insertmacro MUI_DESCRIPTION_TEXT ${SEC_VST3} "$(D_VST3)"
  !insertmacro MUI_DESCRIPTION_TEXT ${SEC_CLAP} "$(D_CLAP)"
!insertmacro MUI_FUNCTION_DESCRIPTION_END

Function .onInit
  SetRegView 64
  ${IfNot} ${RunningX64}
    MessageBox MB_OK|MB_ICONSTOP "$(NOT64)" /SD IDOK
    Abort
  ${EndIf}
!ifndef TEST_ROOT
  ; an update goes where the app already is
  ReadRegStr $0 HKLM "${UNINST}" "InstallLocation"
  ${If} $0 != ""
    StrCpy $INSTDIR $0
  ${EndIf}
  ; setups made by Tauri (before this one) installed for one user
  ReadRegStr $0 HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\${PRODUCT}" "UninstallString"
  ${If} $0 != ""
    MessageBox MB_YESNO|MB_ICONQUESTION "$(OLD)" /SD IDNO IDNO keep
    ExecWait '$0 /S'
    keep:
  ${EndIf}
!endif
FunctionEnd

Function .onSelChange
  ${IfNot} ${SectionIsSelected} ${SEC_APP}
  ${AndIfNot} ${SectionIsSelected} ${SEC_VST3}
  ${AndIfNot} ${SectionIsSelected} ${SEC_CLAP}
    MessageBox MB_OK|MB_ICONINFORMATION "$(NONE)" /SD IDOK
    !insertmacro SelectSection ${SEC_APP}
  ${EndIf}
FunctionEnd

; Presets, banks and settings (%APPDATA%\com.sycore.z16 or the folder chosen in the app) stay.
Section "Uninstall"
  SetRegView 64
  Push "$INSTDIR\${EXE}"
  Call un.WaitFree
  ReadRegDWORD $0 ${HIVE} "${UNINST}" "HasVST3"
  ${If} $0 == 1
    Push "${VST3BIN}"
    Call un.WaitFree
    RMDir /r "${VST3DIR}\${PRODUCT}.vst3"
  ${EndIf}
  ReadRegDWORD $0 ${HIVE} "${UNINST}" "HasCLAP"
  ${If} $0 == 1
    Push "${CLAPDIR}\${PRODUCT}.clap"
    Call un.WaitFree
    Delete "${CLAPDIR}\${PRODUCT}.clap"
  ${EndIf}
  Delete "${MENU}\${PRODUCT}.lnk"
  Delete "$INSTDIR\${EXE}"
  Delete "$INSTDIR\Factory Sounds\Z-16_*.z16"
  RMDir "$INSTDIR\Factory Sounds"
  Delete "$INSTDIR\LICENSE.txt"
  Delete "$INSTDIR\THIRD-PARTY-NOTICES.txt"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"
  DeleteRegKey ${HIVE} "${UNINST}"
SectionEnd
