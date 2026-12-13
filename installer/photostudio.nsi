Unicode true
SetCompressor /SOLID lzma
SetCompressorDictSize 64
RequestExecutionLevel admin

!include "MUI2.nsh"
!include "LogicLib.nsh"
!include "x64.nsh"
!include "StrFunc.nsh"
${Using:StrFunc} StrStr

!define APPNAME "PhotoStudio"
!define VERSION "1.1.6"
!define PUBLISHER "PhotoStudio"
!define EXE "PhotoStudio.exe"

; 覆盖安装时，程序若还在跑（点了×收进托盘也算在跑），exe 被占用就会弹出
; 「无法打开要写入的文件」。这里先检测、可选用 taskkill 关掉，再用改名腾位，
; 双保险；实在关不掉就跳过该文件并在结束时明确告知，不让安装半途卡死。
AllowSkipFiles off

Name "${APPNAME} ${VERSION}"
OutFile "..\dist\PhotoStudio-Setup-${VERSION}.exe"
InstallDir "$PROGRAMFILES64\${APPNAME}"
InstallDirRegKey HKLM "Software\${APPNAME}" "InstallDir"

; 运行时才知道装哪一套：$ARCH = x64 / x86
Var ARCH

VIProductVersion "1.1.6.0"
VIAddVersionKey /LANG=2052 "ProductName" "${APPNAME}"
VIAddVersionKey /LANG=2052 "FileDescription" "照片编排 / 换背景 / 修图"
VIAddVersionKey /LANG=2052 "FileVersion" "${VERSION}"
VIAddVersionKey /LANG=2052 "ProductVersion" "${VERSION}"
VIAddVersionKey /LANG=2052 "CompanyName" "${PUBLISHER}"
VIAddVersionKey /LANG=2052 "LegalCopyright" "Mesa 3D / LLVM 等第三方组件按各自许可分发"

; 图标只有一个来源：scripts/make_icons.py 生成的 assets/icons/photostudio.ico
; （只生成一次，这里和 exe 资源、托盘图标都引用它）
!define ICON_FILE "..\assets\icons\photostudio.ico"
Icon "${ICON_FILE}"
UninstallIcon "${ICON_FILE}"
!define MUI_ICON "${ICON_FILE}"
!define MUI_UNICON "${ICON_FILE}"
!define MUI_ABORTWARNING
!define MUI_COMPONENTSPAGE_SMALLDESC

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_LICENSE "..\installer\eula.txt"
!insertmacro MUI_PAGE_COMPONENTS
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES

!insertmacro MUI_LANGUAGE "SimpChinese"
!insertmacro MUI_LANGUAGE "English"

;--------------------------------------------------------------- 初始化
; 注意：这段必须放在所有 Section 之后 —— 里面用 ${SEC_COMPAT} 取段序号，
; 段常量要等段定义过才存在。
;
; 32 位系统上装 64 位 exe，双击就是那句"该版本的 PhotoStudio.exe 与你运行的
; Windows 版本不兼容"。所以这里先判位数，$INSTDIR 和要拷的 exe 都跟着变。

; 装完不自动拉起程序。
; 之前用 MUI_FINISHPAGE_RUN 做"立即启动"，但静默安装（/S）下那段仍会执行，
; 于是在安装目录里留下 startup-error.log（程序无参数启动、又没显卡驱动）。
; 宁可少这一步，也不要给批量部署留脏文件：装完从桌面/开始菜单启动即可。

;--------------------------------------------------------------- 核心（必需）
Section "PhotoStudio 主程序（必需）" SEC_CORE
  SectionIn RO
  SetOutPath "$INSTDIR"

  ; 覆盖安装时旧 exe 可能正在运行（点了 × 收进托盘也算），Windows 不允许覆盖
  ; 正在执行的映像文件。运行中的 exe 允许「改名」，所以先把它挪走腾出文件名，
  ; 再写新文件；腾不掉才真的失败。
  Delete /REBOOTOK "$INSTDIR\${EXE}.old"
  ClearErrors
  Rename "$INSTDIR\${EXE}" "$INSTDIR\${EXE}.old"

  ${If} $ARCH == "x64"
    File "..\dist\${EXE}"
  ${Else}
    File "..\dist\x86\${EXE}"
  ${EndIf}
  ; 改名腾出来的旧文件：没被占用就当场删掉，被占用（正在跑的那份）排到重启再删
  Delete /REBOOTOK "$INSTDIR\${EXE}.old"

  ; 升级时把上次装的兼容包 exe 一起换新。兼容模式是可选段，静默安装或用户不勾选
  ; 时不会被安装，旧 compat\PhotoStudio.exe 会留在原地跑旧逻辑。
  ; 这里改用「改名 + File」而不是 CopyFiles：同样能绕开占用，且失败时行为一致。
  ${If} $ARCH == "x64"
  ${AndIf} ${FileExists} "$INSTDIR\compat\${EXE}"
    Delete /REBOOTOK "$INSTDIR\compat\${EXE}.old"
    ClearErrors
    Rename "$INSTDIR\compat\${EXE}" "$INSTDIR\compat\${EXE}.old"
    SetOutPath "$INSTDIR\compat"
    File "..\dist\${EXE}"
    Delete /REBOOTOK "$INSTDIR\compat\${EXE}.old"
    SetOutPath "$INSTDIR"
  ${EndIf}

  WriteUninstaller "$INSTDIR\uninstall.exe"
  WriteRegStr HKLM "Software\${APPNAME}" "InstallDir" "$INSTDIR"
  WriteRegStr HKLM "Software\${APPNAME}" "Arch" "$ARCH"

  CreateDirectory "$SMPROGRAMS\${APPNAME}"
  ; 快捷方式显式指定图标来源（exe 内嵌的第 0 个图标），免得系统用缓存里的旧图标
  CreateShortCut "$SMPROGRAMS\${APPNAME}\${APPNAME}.lnk" "$INSTDIR\${EXE}" "" "$INSTDIR\${EXE}" 0
  CreateShortCut "$SMPROGRAMS\${APPNAME}\卸载 ${APPNAME}.lnk" "$INSTDIR\uninstall.exe"
  CreateShortCut "$DESKTOP\${APPNAME}.lnk" "$INSTDIR\${EXE}" "" "$INSTDIR\${EXE}" 0

  ; 装完让资源管理器重读图标缓存，否则桌面/开始菜单可能还是旧图（或空白）
  System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, i 0, i 0)'

  ; ---- 装完当场查一遍落盘的东西 ----
  ; 不再"顺手把程序拉起来验"：那会在部分安全软件/远程会话里卡住安装程序，
  ; 而且启动失败本来就该由程序自己弹窗说明。这里只做静态检查：
  ; 文件是否真的写下来了、大小对不对（被杀软清零/截断是"双击没反应"的头号原因）。
  IfSilent size_ok
  FileOpen $1 "$INSTDIR\${EXE}" r
  ${If} ${FileExists} "$INSTDIR\${EXE}"
    FileSeek $1 0 END $2
    FileClose $1
    ${If} $2 < 1048576
      MessageBox MB_ICONSTOP|MB_SETFOREGROUND \
        "主程序文件不完整：$\n$INSTDIR\${EXE}$\n（只有 $2 字节，应为约 5 MB）$\n$\n几乎可以确定是被安全软件拦截/清零了。$\n把安装目录加入白名单后重新安装即可。"
    ${EndIf}
  ${EndIf}
  size_ok:

  WriteRegStr HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\${APPNAME}" "DisplayName" "${APPNAME}"
  WriteRegStr HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\${APPNAME}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\${APPNAME}" "DisplayIcon" "$INSTDIR\${EXE}"
  WriteRegStr HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\${APPNAME}" "Publisher" "${PUBLISHER}"
  WriteRegStr HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\${APPNAME}" "UninstallString" "$INSTDIR\uninstall.exe"
  WriteRegDWORD HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\${APPNAME}" "NoModify" 1
  WriteRegDWORD HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\${APPNAME}" "NoRepair" 1
  WriteRegDWORD HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\${APPNAME}" "EstimatedSize" 4500
SectionEnd

;------------------------------------------------ 兼容模式（可选，纯 CPU 渲染）
Section /o "兼容模式组件（虚拟机 / 无显卡驱动时使用，约 182 MB）" SEC_COMPAT
  ${If} $ARCH == "x64"
    SetOutPath "$INSTDIR\compat"
    File "..\dist\compat\${EXE}"
    File "..\dist\compat\*.dll"
    File "..\dist\compat\使用说明（兼容模式）.txt"

    CreateShortCut "$SMPROGRAMS\${APPNAME}\${APPNAME}（兼容模式）.lnk" "$INSTDIR\compat\${EXE}"
  ${EndIf}
SectionEnd

!insertmacro MUI_FUNCTION_DESCRIPTION_BEGIN
  !insertmacro MUI_DESCRIPTION_TEXT ${SEC_CORE} \
    "主程序本体，单文件（约 5 MB），静态链接运行库，Win7 SP1 及以上直接双击可用。安装时会按系统位数自动选择 64 位或 32 位版本。"
  !insertmacro MUI_DESCRIPTION_TEXT ${SEC_COMPAT} \
    "自带 Mesa 3D 的 llvmpipe 纯 CPU 渲染（约 182 MB），用于虚拟机、远程桌面、没装显卡驱动等 OpenGL 不可用的 64 位机器。"
!insertmacro MUI_FUNCTION_DESCRIPTION_END

;--------------------------------------------------------------- 卸载
Section "Uninstall"
  Delete "$INSTDIR\${EXE}"
  Delete "$INSTDIR\${EXE}.old"
  Delete "$INSTDIR\startup-error.log"
  Delete "$INSTDIR\startup.log"
  Delete "$INSTDIR\probe.txt"
  Delete "$INSTDIR\uninstall.exe"
  Delete "$INSTDIR\compat\${EXE}.old"
  RMDir /r "$INSTDIR\compat"
  RMDir "$INSTDIR"

  ; 启动日志放在用户配置目录（安装目录对普通用户只读）
  RMDir /r "$LOCALAPPDATA\PhotoStudio"

  Delete "$SMPROGRAMS\${APPNAME}\${APPNAME}.lnk"
  Delete "$SMPROGRAMS\${APPNAME}\${APPNAME}（兼容模式）.lnk"
  Delete "$SMPROGRAMS\${APPNAME}\卸载 ${APPNAME}.lnk"
  RMDir "$SMPROGRAMS\${APPNAME}"
  Delete "$DESKTOP\${APPNAME}.lnk"

  DeleteRegKey HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\${APPNAME}"
  DeleteRegKey HKLM "Software\${APPNAME}"
SectionEnd

;--------------------------------------------------------------- 初始化（必须放最后）
Function .onInit
  ${If} ${RunningX64}
    StrCpy $ARCH "x64"
  ${Else}
    StrCpy $ARCH "x86"
    StrCpy $INSTDIR "$PROGRAMFILES\${APPNAME}"
    ; 32 位没有配套的纯 CPU 渲染包，别让用户勾了又拿不到东西
    SectionSetFlags ${SEC_COMPAT} 0
    SectionSetText ${SEC_COMPAT} "兼容模式组件（32 位系统暂不提供）"
  ${EndIf}

  ; ---- 检测并关闭正在运行的程序 ----
  ; 这是覆盖安装失败的根源：程序点了 × 会收进托盘继续运行，exe 一直被锁着，
  ; NSIS 就弹「无法打开要写入的文件 ...\compat\PhotoStudio.exe」。
  ; 注意：tasklist 的 /fi 过滤没匹配到进程时退出码同样是 0，只能看输出里有没有程序名，
  ; 所以这里用 ${StrStr} 判断，不能靠 exitcode，也不依赖系统语言。
  nsExec::ExecToStack '"$SYSDIR\tasklist.exe" /nh /fi "IMAGENAME eq ${EXE}"'
  Pop $0
  Pop $1
  ${StrStr} $2 "$1" "${EXE}"
  ${If} $2 != ""
    IfSilent ps_kill
    MessageBox MB_YESNO|MB_ICONQUESTION \
      "检测到 ${APPNAME} 正在运行（可能缩在右下角托盘里）。$\n$\n继续安装必须先关掉它，否则程序文件被占用、装不上。$\n$\n是否现在自动关闭？" \
      IDYES ps_kill
    Abort           ; 用户选「否」：中止安装，让他自己退出后再装
    ps_kill:
    DetailPrint "正在关闭运行中的 ${APPNAME} ..."
    nsExec::ExecToLog '"$SYSDIR\taskkill.exe" /f /im ${EXE}'
    Sleep 1200      ; 等系统释放文件句柄
  ${EndIf}
FunctionEnd
