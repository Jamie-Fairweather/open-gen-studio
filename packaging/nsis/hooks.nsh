; Open Gen Studio NSIS installer hooks (bundle > windows > nsis > installerHooks).
;
; Tauri's "Delete the application data" box only removes folders named after the bundle id
; (studio.opengen). The real data lives elsewhere: the library (default or a folder the user
; picked, often 50-200 GB), %APPDATA%\Open Gen Studio, ComfyUI under %USERPROFILE%\.ogs and
; the saved tokens. When the box is ticked, the app's own `--remove-app-data` clean-up finds
; and removes all of it, using the same rules as Settings > Storage > Remove all app data.
;
; The app executable is deleted before the post-uninstall hook runs, so a copy is kept in
; the uninstaller's temporary plugins folder first. The copy runs after the template has
; closed a running app, so nothing holds the files open.

!macro NSIS_HOOK_PREUNINSTALL
  ${If} $DeleteAppDataCheckboxState = 1
  ${AndIf} $UpdateMode <> 1
    InitPluginsDir
    CopyFiles /SILENT "$INSTDIR\${MAINBINARYNAME}.exe" "$PLUGINSDIR\ogs-remove-app-data.exe"
  ${EndIf}
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  ${If} $DeleteAppDataCheckboxState = 1
  ${AndIf} $UpdateMode <> 1
  ${AndIf} ${FileExists} "$PLUGINSDIR\ogs-remove-app-data.exe"
    DetailPrint "Removing Open Gen Studio data (models, runtime, gallery)..."
    ExecWait '"$PLUGINSDIR\ogs-remove-app-data.exe" --remove-app-data' $0
    ${If} $0 <> 0
      DetailPrint "Some Open Gen Studio data couldn't be removed. See %APPDATA%\Open Gen Studio."
    ${EndIf}
    Delete "$PLUGINSDIR\ogs-remove-app-data.exe"
  ${EndIf}
!macroend
