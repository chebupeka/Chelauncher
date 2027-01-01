Unicode true
!include "LogicLib.nsh"
!include "MUI2.nsh"
!include "WinVer.nsh"

!define UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\Chelauncher"
!define WEBVIEW_KEY "Software\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}"

Name "Chelauncher"
OutFile "${SETUP_FILE}"
InstallDir "$LOCALAPPDATA\Programs\Chelauncher"
InstallDirRegKey HKCU "${UNINSTALL_KEY}" "InstallLocation"
RequestExecutionLevel user
SetCompressor lzma
VIProductVersion "${PRODUCT_VERSION}.0"
VIAddVersionKey "ProductName" "Chelauncher"
VIAddVersionKey "FileDescription" "Chelauncher Setup"
VIAddVersionKey "FileVersion" "${PRODUCT_VERSION}"
VIAddVersionKey "ProductVersion" "${PRODUCT_VERSION}"
VIAddVersionKey "LegalCopyright" "Chelauncher contributors"

!define MUI_ICON "..\apps\desktop\src-tauri\icons\icon.ico"
!define MUI_ABORTWARNING
!define MUI_FINISHPAGE_RUN "$INSTDIR\Chelauncher.exe"
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"
!insertmacro MUI_LANGUAGE "Russian"

LangString UnsupportedWindows ${LANG_ENGLISH} "Chelauncher requires Windows 10 or 11."
LangString UnsupportedWindows ${LANG_RUSSIAN} "Для Chelauncher нужна Windows 10 или 11."
LangString WebViewFailed ${LANG_ENGLISH} "Could not install Microsoft Edge WebView2. Check your internet connection and try again."
LangString WebViewFailed ${LANG_RUSSIAN} "Не удалось установить Microsoft Edge WebView2. Проверьте подключение к интернету и повторите установку."
LangString CloseLauncher ${LANG_ENGLISH} "Close Chelauncher and try again."
LangString CloseLauncher ${LANG_RUSSIAN} "Закройте Chelauncher и повторите операцию."

Function .onInit
  System::Call 'kernel32::GetUserDefaultUILanguage() i.r0'
  ${If} $0 = ${LANG_RUSSIAN}
    StrCpy $LANGUAGE ${LANG_RUSSIAN}
  ${EndIf}
  ${IfNot} ${AtLeastWin10}
    MessageBox MB_OK|MB_ICONSTOP "$(UnsupportedWindows)" /SD IDOK
    Abort
  ${EndIf}
FunctionEnd

Function EnsureWebView
  SetRegView 32
  ReadRegStr $0 HKLM "${WEBVIEW_KEY}" "pv"
  ${If} $0 != ""
  ${AndIf} $0 != "0.0.0.0"
    Return
  ${EndIf}
  ReadRegStr $0 HKCU "${WEBVIEW_KEY}" "pv"
  ${If} $0 != ""
  ${AndIf} $0 != "0.0.0.0"
    Return
  ${EndIf}

  InitPluginsDir
  DetailPrint "Microsoft Edge WebView2"
  System::Call 'kernel32::SetEnvironmentVariable(t "CHELAUNCHER_SETUP_TEMP", t "$PLUGINSDIR")'
  nsExec::ExecToLog `"$SYSDIR\WindowsPowerShell\v1.0\powershell.exe" -NoProfile -NonInteractive -Command "$$ErrorActionPreference='Stop'; $$setup=Join-Path $$env:CHELAUNCHER_SETUP_TEMP 'WebView2Setup.exe'; Invoke-WebRequest -UseBasicParsing -Uri 'https://go.microsoft.com/fwlink/p/?LinkId=2124703' -OutFile $$setup; $$signature=Get-AuthenticodeSignature -LiteralPath $$setup; if ($$signature.Status -ne 'Valid' -or $$signature.SignerCertificate.Subject -notmatch '(^|, *)O=Microsoft Corporation(,|$$)') { exit 1 }; exit (Start-Process -FilePath $$setup -ArgumentList '/silent','/install' -WindowStyle Hidden -PassThru -Wait).ExitCode"`
  Pop $0
  ${If} $0 != "0"
    MessageBox MB_OK|MB_ICONSTOP "$(WebViewFailed)" /SD IDOK
    SetErrorLevel 1
    Abort
  ${EndIf}
FunctionEnd

Section "Chelauncher"
  SetShellVarContext current
  Call EnsureWebView
  SetOutPath "$INSTDIR"
  File "/oname=Chelauncher.exe" "${LAUNCHER_FILE}"
  WriteUninstaller "$INSTDIR\Uninstall.exe"
  CreateShortcut "$SMPROGRAMS\Chelauncher.lnk" "$INSTDIR\Chelauncher.exe"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayName" "Chelauncher"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayVersion" "${PRODUCT_VERSION}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayIcon" "$INSTDIR\Chelauncher.exe"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoRepair" 1
SectionEnd

Section "Uninstall"
  SetShellVarContext current
  ClearErrors
  Delete "$INSTDIR\Chelauncher.exe"
  ${If} ${Errors}
    MessageBox MB_OK|MB_ICONSTOP "$(CloseLauncher)" /SD IDOK
    SetErrorLevel 1
    Abort
  ${EndIf}
  Delete "$SMPROGRAMS\Chelauncher.lnk"
  DeleteRegKey HKCU "${UNINSTALL_KEY}"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"
SectionEnd
