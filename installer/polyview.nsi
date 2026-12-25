Unicode true
!include "MUI2.nsh"
!include "x64.nsh"
!include "LogicLib.nsh"

!define APP "Polyview"
!define VERSION "1.1.0"
!define WEBSITE "https://sanjaya3d.github.io/PolyView/"
!define PUBLISHER "SANJAYA3D"
; Must match CLSID in thumbs/src/lib.rs
!define CLSID "{7B1F4C2E-9A63-4D0E-8C35-2F6E1A9B4D71}"
!define THUMB "{E357FCCD-A995-4576-B01F-234630154E96}"
!define UNKEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\${APP}"

Name "${APP}"
OutFile "..\dist\Polyview-Setup.exe"
InstallDir "$PROGRAMFILES64\${APP}"
InstallDirRegKey HKLM "Software\${APP}" "InstallDir"
RequestExecutionLevel admin
SetCompressor /SOLID lzma

!define MUI_ICON "..\assets\polyview.ico"
!define MUI_UNICON "..\assets\polyview.ico"
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_COMPONENTS
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_RUN
!define MUI_FINISHPAGE_RUN_TEXT "Start Polyview"
!define MUI_FINISHPAGE_RUN_FUNCTION StartApp
!define MUI_FINISHPAGE_LINK "Visit website"
!define MUI_FINISHPAGE_LINK_LOCATION "${WEBSITE}"
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

; Started through Explorer, so the app does not run as administrator.
Function StartApp
  Exec '"$WINDIR\explorer.exe" "$INSTDIR\Polyview.exe"'
FunctionEnd

Function .onInit
  ${IfNot} ${RunningX64}
    MessageBox MB_ICONSTOP "Polyview needs 64-bit Windows."
    Abort
  ${EndIf}
  SetRegView 64
  ReadRegStr $0 HKLM "Software\${APP}" "InstallDir"
  ${If} $0 != ""
    StrCpy $INSTDIR $0
  ${EndIf}
FunctionEnd

Function un.onInit
  SetRegView 64
FunctionEnd

; Explorer may still be using the old DLL, so move it out of the way first.
!macro RemoveDll
  ${If} ${FileExists} "$INSTDIR\polyview_thumbs.dll"
    GetTempFileName $1 "$INSTDIR"
    Delete $1
    Rename "$INSTDIR\polyview_thumbs.dll" $1
    Delete /REBOOTOK $1
  ${EndIf}
!macroend

Section "Polyview (required)" SecApp
  SectionIn RO
  SetOutPath "$INSTDIR"
  SetOverwrite try
  retry:
  ClearErrors
  File "..\dist\Polyview.exe"
  IfErrors 0 copied
    MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "Please close Polyview, then click Retry." /SD IDCANCEL IDRETRY retry
    Abort
  copied:
  WriteUninstaller "$INSTDIR\Uninstall.exe"
  CreateShortcut "$SMPROGRAMS\${APP}.lnk" "$INSTDIR\Polyview.exe"

  WriteRegStr HKLM "Software\${APP}" "InstallDir" "$INSTDIR"
  WriteRegStr HKLM "${UNKEY}" "DisplayName" "${APP}"
  WriteRegStr HKLM "${UNKEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKLM "${UNKEY}" "Publisher" "${PUBLISHER}"
  WriteRegStr HKLM "${UNKEY}" "DisplayIcon" "$INSTDIR\Polyview.exe"
  WriteRegStr HKLM "${UNKEY}" "URLInfoAbout" "${WEBSITE}"
  WriteRegStr HKLM "${UNKEY}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegDWORD HKLM "${UNKEY}" "NoModify" 1
  WriteRegDWORD HKLM "${UNKEY}" "NoRepair" 1
SectionEnd

!macro Associate EXT
  WriteRegStr HKLM "Software\Classes\.${EXT}\OpenWithProgids" "Polyview.Model" ""
  WriteRegStr HKLM "Software\${APP}\Capabilities\FileAssociations" ".${EXT}" "Polyview.Model"
!macroend

Section "Add to the Open with menu" SecOpen
  WriteRegStr HKLM "Software\Classes\Polyview.Model" "" "3D model"
  WriteRegStr HKLM "Software\Classes\Polyview.Model\DefaultIcon" "" "$INSTDIR\Polyview.exe,0"
  WriteRegStr HKLM "Software\Classes\Polyview.Model\shell\open\command" "" '"$INSTDIR\Polyview.exe" "%1"'
  WriteRegStr HKLM "Software\${APP}\Capabilities" "ApplicationName" "${APP}"
  WriteRegStr HKLM "Software\${APP}\Capabilities" "ApplicationDescription" "3D model viewer"
  WriteRegStr HKLM "Software\RegisteredApplications" "${APP}" "Software\${APP}\Capabilities"
  !insertmacro Associate glb
  !insertmacro Associate gltf
  !insertmacro Associate obj
  !insertmacro Associate stl
  !insertmacro Associate fbx
SectionEnd

; Remember any other app's thumbnail handler, to put it back on uninstall.
!macro SetThumb KEY
  ReadRegStr $0 HKLM "${KEY}\ShellEx\${THUMB}" ""
  ${If} $0 != "${CLSID}"
    WriteRegStr HKLM "Software\${APP}\Previous" "${KEY}" "$0"
  ${EndIf}
  WriteRegStr HKLM "${KEY}\ShellEx\${THUMB}" "" "${CLSID}"
!macroend

!macro RestoreThumb KEY
  ReadRegStr $0 HKLM "${KEY}\ShellEx\${THUMB}" ""
  ${If} $0 == "${CLSID}"
    ReadRegStr $1 HKLM "Software\${APP}\Previous" "${KEY}"
    ${If} $1 == ""
      DeleteRegKey HKLM "${KEY}\ShellEx\${THUMB}"
    ${Else}
      WriteRegStr HKLM "${KEY}\ShellEx\${THUMB}" "" "$1"
    ${EndIf}
  ${EndIf}
!macroend

!macro ForEachType ACTION
  !insertmacro ${ACTION} "Software\Classes\.glb"
  !insertmacro ${ACTION} "Software\Classes\.gltf"
  !insertmacro ${ACTION} "Software\Classes\.obj"
  !insertmacro ${ACTION} "Software\Classes\.stl"
  !insertmacro ${ACTION} "Software\Classes\.fbx"
  !insertmacro ${ACTION} "Software\Classes\SystemFileAssociations\.glb"
  !insertmacro ${ACTION} "Software\Classes\SystemFileAssociations\.gltf"
  !insertmacro ${ACTION} "Software\Classes\SystemFileAssociations\.obj"
  !insertmacro ${ACTION} "Software\Classes\SystemFileAssociations\.stl"
  !insertmacro ${ACTION} "Software\Classes\SystemFileAssociations\.fbx"
!macroend

!macro RefreshExplorer
  System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)'
!macroend

Section "Thumbnails in File Explorer" SecThumb
  !insertmacro RemoveDll
  SetOutPath "$INSTDIR"
  File "..\dist\polyview_thumbs.dll"
  WriteRegStr HKLM "Software\Classes\CLSID\${CLSID}" "" "Polyview Thumbnails"
  WriteRegDWORD HKLM "Software\Classes\CLSID\${CLSID}" "DisableProcessIsolation" 1
  WriteRegStr HKLM "Software\Classes\CLSID\${CLSID}\InprocServer32" "" "$INSTDIR\polyview_thumbs.dll"
  WriteRegStr HKLM "Software\Classes\CLSID\${CLSID}\InprocServer32" "ThreadingModel" "Apartment"
  !insertmacro ForEachType SetThumb
SectionEnd

Section /o "Desktop shortcut" SecDesk
  CreateShortcut "$DESKTOP\${APP}.lnk" "$INSTDIR\Polyview.exe"
SectionEnd

Section -Refresh
  !insertmacro RefreshExplorer
SectionEnd

!macro Forget EXT
  DeleteRegValue HKLM "Software\Classes\.${EXT}\OpenWithProgids" "Polyview.Model"
!macroend

Section "Uninstall"
  !insertmacro ForEachType RestoreThumb
  DeleteRegKey HKLM "Software\Classes\CLSID\${CLSID}"
  !insertmacro Forget glb
  !insertmacro Forget gltf
  !insertmacro Forget obj
  !insertmacro Forget stl
  !insertmacro Forget fbx
  DeleteRegKey HKLM "Software\Classes\Polyview.Model"
  DeleteRegValue HKLM "Software\RegisteredApplications" "${APP}"
  DeleteRegKey HKLM "Software\${APP}"
  DeleteRegKey HKLM "${UNKEY}"

  Delete "$SMPROGRAMS\${APP}.lnk"
  Delete "$DESKTOP\${APP}.lnk"
  !insertmacro RemoveDll
  ; Only our own files, as the chosen folder may hold other things.
  Delete /REBOOTOK "$INSTDIR\Polyview.exe"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"
  !insertmacro RefreshExplorer
SectionEnd
