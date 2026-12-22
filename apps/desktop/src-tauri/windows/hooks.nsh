; KOOMPI Remote's additions to Tauri's NSIS setup (tauri.conf.json, bundle.windows.nsis.installerHooks):
;   - closes and removes the copy that setups before 0.1.8 put in the user's own folder, and
;     makes the shortcuts an update would otherwise skip;
;   - after the files are in place, asks whether a helper may control administrator apps
;     (docs/ARCHITECTURE.md §5.8). An update shows no pages: the app asks instead;
;   - on uninstall, removes the scheduled tasks behind that answer.
; Khmer is in Kantumruy Pro, as in the app (fonts/, the same files as OneLab Control's setup).
; Keep this file UTF-8 with a BOM, or NSIS reads the Khmer as garbage.

Var OldCopyDir      ; the current user's copy from before 0.1.8, or empty
Var FirstHere       ; 1: no copy in Program Files yet
Var KhmerFace
Var KhmerFont
Var KhmerBold
Var AllowRadio
Var NotNowRadio
Var AdminApps       ; exit code of --admin-apps=check: 0 ask, 2 on now, 3 off now

!macro NSIS_HOOK_PREINSTALL
  StrCpy $FirstHere 0
  ReadRegStr $0 SHCTX "${UNINSTKEY}" "DisplayVersion"
  ${If} $0 == ""
    StrCpy $FirstHere 1
  ${EndIf}

  SetShellVarContext current
  ReadRegStr $OldCopyDir HKCU "${MANUPRODUCTKEY}" ""
  ${If} $OldCopyDir == ""
    StrCpy $OldCopyDir "$LOCALAPPDATA\${PRODUCTNAME}"
  ${EndIf}
  !insertmacro SetContext
  ${If} $OldCopyDir == $INSTDIR
  ${OrIfNot} ${FileExists} "$OldCopyDir\${MAINBINARYNAME}.exe"
    StrCpy $OldCopyDir ""
  ${EndIf}
  ${If} $OldCopyDir != ""
    !insertmacro CheckIfAppIsRunning "$OldCopyDir\${MAINBINARYNAME}.exe" "${PRODUCTNAME}"
  ${EndIf}
!macroend

!macro NSIS_HOOK_POSTINSTALL
  ; An update makes no shortcuts (it expects them), but the old copy's go with it.
  ${If} $UpdateMode = 1
  ${AndIf} $FirstHere = 1
  ${AndIf} $NoShortcutMode <> 1
    CreateShortcut "$SMPROGRAMS\${PRODUCTNAME}.lnk" "$INSTDIR\${MAINBINARYNAME}.exe"
    !insertmacro SetLnkAppUserModelId "$SMPROGRAMS\${PRODUCTNAME}.lnk"
    SetShellVarContext current
    StrCpy $R8 0
    ${If} $OldCopyDir == ""
    ${OrIf} ${FileExists} "$DESKTOP\${PRODUCTNAME}.lnk"
      StrCpy $R8 1
    ${EndIf}
    !insertmacro SetContext
    ${If} $R8 = 1
      CreateShortcut "$DESKTOP\${PRODUCTNAME}.lnk" "$INSTDIR\${MAINBINARYNAME}.exe"
      !insertmacro SetLnkAppUserModelId "$DESKTOP\${PRODUCTNAME}.lnk"
    ${EndIf}
  ${EndIf}

  ; A taskbar pin made for the old copy: point it at this one.
  ${If} $OldCopyDir != ""
    SetShellVarContext current
    StrCpy $R9 "$APPDATA\Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar\${PRODUCTNAME}.lnk"
    !insertmacro SetContext
    ${If} ${FileExists} "$R9"
      !insertmacro IsShortcutTarget "$R9" "$OldCopyDir\${MAINBINARYNAME}.exe"
      Pop $R8
      ${If} $R8 = 1
        !insertmacro SetShortcutTarget "$R9" "$INSTDIR\${MAINBINARYNAME}.exe"
      ${EndIf}
    ${EndIf}
  ${EndIf}

  ; As the signed-in user, who may not be the administrator that setup runs as.
  nsis_tauri_utils::RunAsUser "$INSTDIR\${MAINBINARYNAME}.exe" "--remove-old-copy"
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  ${If} $UpdateMode <> 1
    ExecWait '"$INSTDIR\${MAINBINARYNAME}.exe" --admin-apps=remove'
  ${EndIf}
!macroend

; The page between "Installing" and "Finish" (this macro is inserted between the two). Its functions are in
; the macro too: they use names that installer.nsi defines after it includes this file.
!macro NSIS_HOOK_PREFINISHPAGE
  Page custom AdminAppsPage AdminAppsLeave

!define /ifndef FR_PRIVATE 0x10

; For this setup only (FR_PRIVATE): other programs do not see it.
Function LoadKhmerFont
  StrCpy $KhmerFace "Khmer UI"
  InitPluginsDir
  File "/oname=$PLUGINSDIR\KantumruyPro-Regular.ttf" "${TAURIDIR}/windows/fonts/KantumruyPro-Regular.ttf"
  File "/oname=$PLUGINSDIR\KantumruyPro-Bold.ttf" "${TAURIDIR}/windows/fonts/KantumruyPro-Bold.ttf"
  System::Call 'gdi32::AddFontResourceExW(w "$PLUGINSDIR\KantumruyPro-Regular.ttf", i ${FR_PRIVATE}, p 0) i .r0'
  System::Call 'gdi32::AddFontResourceExW(w "$PLUGINSDIR\KantumruyPro-Bold.ttf", i ${FR_PRIVATE}, p 0) i .r1'
  ${If} $0 > 0
  ${AndIf} $1 > 0
    StrCpy $KhmerFace "Kantumruy Pro"
  ${EndIf}
  CreateFont $KhmerFont "$KhmerFace" 9
  CreateFont $KhmerBold "$KhmerFace" 9 700
FunctionEnd

; Lets go of the font files, so setup can delete its own folder of them.
Function .onGUIEnd
  System::Call 'gdi32::RemoveFontResourceExW(w "$PLUGINSDIR\KantumruyPro-Regular.ttf", i ${FR_PRIVATE}, p 0)'
  System::Call 'gdi32::RemoveFontResourceExW(w "$PLUGINSDIR\KantumruyPro-Bold.ttf", i ${FR_PRIVATE}, p 0)'
FunctionEnd

; Each choice in English, then Khmer. Sizes in dialog units: the page is 300 x 140.
Function AdminAppsPage
  ${GetOptions} $CMDLINE "/P" $0
  ${IfNot} ${Errors}
    Abort
  ${EndIf}
  ; Not when it cannot work here: setup ran with another person's administrator password, the
  ; app is not in Program Files, or Windows runs everything as administrator anyway.
  StrCpy $AdminApps 1
  ClearErrors
  ExecWait '"$INSTDIR\${MAINBINARYNAME}.exe" --admin-apps=check' $AdminApps
  ${If} ${Errors}
  ${OrIf} $AdminApps = 1
    Abort
  ${EndIf}

  !insertmacro MUI_HEADER_TEXT "Let your helper control administrator apps?" "Such as Windows Terminal (Admin). You can change this at any time."
  nsDialogs::Create 1018
  Pop $0
  ${If} $0 == error
    Abort
  ${EndIf}
  Call LoadKhmerFont

  ${NSD_CreateRadioButton} 0 0 100% 12u "&Allow  ·  អនុញ្ញាត"
  Pop $AllowRadio
  SendMessage $AllowRadio ${WM_SETFONT} $KhmerBold 0
  ${NSD_OnClick} $AllowRadio AdminAppsChosen
  ${NSD_CreateLabel} 14u 12u -14u 26u "KOOMPI Remote always opens as administrator. Someone you let control this computer can then control everything on it, so only accept people you trust."
  Pop $0
  ${NSD_CreateLabel} 14u 38u -14u 24u "KOOMPI Remote បើកជា administrator ជានិច្ច។ អ្នកដែលអ្នកអនុញ្ញាតឱ្យបញ្ជាកុំព្យូទ័រនេះ អាចបញ្ជាអ្វីៗទាំងអស់លើវា ដូច្នេះសូមទទួលតែមនុស្សដែលអ្នកទុកចិត្ត។"
  Pop $0
  SendMessage $0 ${WM_SETFONT} $KhmerFont 0

  ${NSD_CreateRadioButton} 0 67u 100% 12u "&Not now  ·  កុំទាន់"
  Pop $NotNowRadio
  SendMessage $NotNowRadio ${WM_SETFONT} $KhmerBold 0
  ${NSD_OnClick} $NotNowRadio AdminAppsChosen
  ${NSD_CreateLabel} 14u 79u -14u 17u "Your helper sees administrator apps, but cannot click or type in them."
  Pop $0
  ${NSD_CreateLabel} 14u 92u -14u 14u "អ្នកជួយអាចមើលឃើញកម្មវិធី administrator ប៉ុន្តែមិនអាចចុច ឬវាយអក្សរក្នុងវាបានទេ។"
  Pop $0
  SendMessage $0 ${WM_SETFONT} $KhmerFont 0

  ${NSD_CreateLabel} 0 112u 100% 10u "To change it later: KOOMPI Remote, Settings, Permissions."
  Pop $0
  ${NSD_CreateLabel} 0 122u 100% 14u "ដើម្បីប្ដូរពេលក្រោយ៖ KOOMPI Remote › ការកំណត់ › សិទ្ធិ។"
  Pop $0
  SendMessage $0 ${WM_SETFONT} $KhmerFont 0

  ${If} $AdminApps = 2
    ${NSD_Check} $AllowRadio
  ${ElseIf} $AdminApps = 3
    ${NSD_Check} $NotNowRadio
  ${Else}
    ; Nothing chosen yet: Next waits.
    GetDlgItem $0 $HWNDPARENT 1
    EnableWindow $0 0
  ${EndIf}
  ; The files are in place: there is nothing to go back to.
  GetDlgItem $0 $HWNDPARENT 3
  EnableWindow $0 0
  nsDialogs::Show
FunctionEnd

Function AdminAppsChosen
  Pop $0 ; the button clicked
  GetDlgItem $0 $HWNDPARENT 1
  EnableWindow $0 1
FunctionEnd

Function AdminAppsLeave
  ${NSD_GetState} $AllowRadio $0
  ${NSD_GetState} $NotNowRadio $1
  ${If} $0 == ${BST_CHECKED}
    StrCpy $2 "on"
  ${ElseIf} $1 == ${BST_CHECKED}
    StrCpy $2 "off"
  ${Else}
    Abort
  ${EndIf}
  StrCpy $3 1
  ClearErrors
  ExecWait '"$INSTDIR\${MAINBINARYNAME}.exe" --admin-apps=$2' $3
  ${If} $3 <> 0
    MessageBox MB_ICONEXCLAMATION "Windows did not save this choice. KOOMPI Remote is installed; you can choose again in Settings, Permissions.$\r$\n$\r$\nWindows មិនបានរក្សាទុកជម្រើសនេះទេ។ KOOMPI Remote ត្រូវបានដំឡើងហើយ អ្នកអាចជ្រើសម្ដងទៀតក្នុង ការកំណត់ › សិទ្ធិ។"
  ${EndIf}
FunctionEnd
!macroend
