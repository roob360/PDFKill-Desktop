; Pemasang PDFKill (NSIS). Rancangan: desain/pemasang/PDFKill-Pemasang.figcraft
; Dibangun lewat pemasang/buat-rilis.ps1, yang memberi /DVERSION, /DEXE, /DMODEL, /DKELUAR.
;
; Sengaja sama dengan pemasang aplikasi lama (Tauri): folder %LOCALAPPDATA%\PDFKill, kunci
; Uninstall\PDFKill, pdfkill.exe, dan argumen /P /R /UPDATE. Jadi memasang di atas 1.5.x
; menggantikannya di tempat, dan pembaruan otomatis dari kedua versi memakai berkas yang sama.

Unicode true
!include "MUI2.nsh"
!include "FileFunc.nsh"
!include "LogicLib.nsh"

!ifndef VERSION
  !error "Beri /DVERSION=x.y.z"
!endif

Name "PDFKill"
OutFile "${KELUAR}"
!ifdef UJI
  ; Varian uji: folder, kunci, dan pintasan terpisah agar instalasi nyata tidak tersentuh.
  !define NAMA_DIR "PDFKillUji"
  !define UNKEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\PDFKillUji"
!else
  !define NAMA_DIR "PDFKill"
  !define UNKEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\PDFKill"
!endif
InstallDir "$LOCALAPPDATA\${NAMA_DIR}"
RequestExecutionLevel user
SetCompressor /SOLID lzma
BrandingText "PDFKill ${VERSION}"
VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "PDFKill"
VIAddVersionKey "LegalCopyright" "PDFKill"
VIAddVersionKey "FileDescription" "Pemasang PDFKill"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "ProductVersion" "${VERSION}"

!define MUI_ICON "..\desain\app-icon\pdfkill.ico"
!define MUI_UNICON "..\desain\app-icon\pdfkill.ico"
!define MUI_ABORTWARNING
!define MUI_WELCOMEFINISHPAGE_BITMAP "sisi.bmp"
!define MUI_UNWELCOMEFINISHPAGE_BITMAP "sisi.bmp"
!define MUI_HEADERIMAGE
!define MUI_HEADERIMAGE_BITMAP "kepala.bmp"
!define MUI_HEADERIMAGE_RIGHT

!define MUI_WELCOMEPAGE_TITLE "Selamat datang di PDFKill ${VERSION}"
!define MUI_WELCOMEPAGE_TEXT "Pemasang ini menaruh PDFKill di komputer Anda. Pengaturan, pustaka, tanda tangan, dan berkas .pkp dari versi lama tetap terbaca.$\r$\n$\r$\nTutup PDFKill dulu bila sedang terbuka."
!define MUI_FINISHPAGE_RUN "$INSTDIR\pdfkill.exe"
!define MUI_FINISHPAGE_RUN_TEXT "Buka PDFKill"

; Mode pasif (/P) dari pembaruan otomatis: hanya layar memasang, tanpa pertanyaan.
Var Pasif
!macro LewatiBilaPasif
  ${If} $Pasif == 1
    Abort
  ${EndIf}
!macroend
Function PraSambutan
  !insertmacro LewatiBilaPasif
FunctionEnd
Function PraFolder
  !insertmacro LewatiBilaPasif
FunctionEnd
Function PraSelesai
  !insertmacro LewatiBilaPasif
FunctionEnd

!define MUI_PAGE_CUSTOMFUNCTION_PRE PraSambutan
!insertmacro MUI_PAGE_WELCOME
!define MUI_PAGE_CUSTOMFUNCTION_PRE PraFolder
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!define MUI_PAGE_CUSTOMFUNCTION_PRE PraSelesai
!insertmacro MUI_PAGE_FINISH

!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "Indonesian"

Function .onInit
  ${GetParameters} $0
  ${GetOptions} $0 "/P" $1
  ${IfNot} ${Errors}
    StrCpy $Pasif 1
  ${EndIf}
  ; Pasang di atas pemasangan yang ada (1.5.x atau 2.x) bila ada.
  ReadRegStr $2 HKCU "${UNKEY}" "InstallLocation"
  ${If} $2 != ""
    StrCpy $2 $2 "" 1 ; buang tanda kutip depan
    StrCpy $2 $2 -1   ; dan belakang
    StrCpy $INSTDIR $2
  ${EndIf}
FunctionEnd

Section "PDFKill" SecApp
  SetOutPath "$INSTDIR"
  File "/oname=pdfkill.exe" "${EXE}"
  SetOutPath "$INSTDIR\model\ppocr"
  File "${MODEL}\det.onnx"
  File "${MODEL}\rec.onnx"
  File "${MODEL}\keys.txt"

  SetOutPath "$INSTDIR"
  WriteUninstaller "$INSTDIR\uninstall.exe"
  CreateDirectory "$SMPROGRAMS\${NAMA_DIR}"
  CreateShortcut "$SMPROGRAMS\${NAMA_DIR}\PDFKill.lnk" "$INSTDIR\pdfkill.exe"

  WriteRegStr HKCU "${UNKEY}" "DisplayName" "PDFKill"
  WriteRegStr HKCU "${UNKEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNKEY}" "Publisher" "pdfkill"
  WriteRegStr HKCU "${UNKEY}" "DisplayIcon" '"$INSTDIR\pdfkill.exe"'
  WriteRegStr HKCU "${UNKEY}" "InstallLocation" '"$INSTDIR"'
  WriteRegStr HKCU "${UNKEY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKCU "${UNKEY}" "MainBinaryName" "pdfkill.exe"
  WriteRegDWORD HKCU "${UNKEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNKEY}" "NoRepair" 1
  ${GetSize} "$INSTDIR" "/S=0K" $3 $4 $5
  WriteRegDWORD HKCU "${UNKEY}" "EstimatedSize" $3

  ; Ikon .pdf/.pkp dan "Buka dengan"; tidak memaksa PDFKill jadi aplikasi bawaan.
  !ifndef UJI
    nsExec::Exec '"$INSTDIR\pdfkill.exe" --daftar-berkas'
    Pop $0
  !endif
  ; Minta Windows menyegarkan cache ikon (SHCNE_ASSOCCHANGED), agar logo baru langsung tampil.
  System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)'
  ${If} $Pasif == 1
    SetAutoClose true
  ${EndIf}
SectionEnd

; /R dari pembaruan: buka lagi PDFKill setelah selesai.
Function .onInstSuccess
  ${GetParameters} $0
  ${GetOptions} $0 "/R" $1
  ${IfNot} ${Errors}
    Exec '"$INSTDIR\pdfkill.exe"'
  ${EndIf}
FunctionEnd

Section "Uninstall"
  !ifndef UJI
    nsExec::Exec '"$INSTDIR\pdfkill.exe" --lepas-berkas'
    Pop $0
  !endif
  Delete "$INSTDIR\pdfkill.exe"
  Delete "$INSTDIR\model\ppocr\det.onnx"
  Delete "$INSTDIR\model\ppocr\rec.onnx"
  Delete "$INSTDIR\model\ppocr\keys.txt"
  RMDir "$INSTDIR\model\ppocr"
  RMDir "$INSTDIR\model"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\${NAMA_DIR}\PDFKill.lnk"
  RMDir "$SMPROGRAMS\${NAMA_DIR}"
  DeleteRegKey HKCU "${UNKEY}"
  ; Pengaturan dan data pengguna (%LOCALAPPDATA%\PDFKill-Rust) sengaja dibiarkan.
SectionEnd
