; What VIceBench tells Windows about scene files when it starts
; (src/scene_files.rs) goes with it.
!macro NSIS_HOOK_POSTUNINSTALL
  DeleteRegKey HKCU "Software\Classes\.vicescene"
  DeleteRegKey HKCU "Software\Classes\VIceBench.Scene"
!macroend
