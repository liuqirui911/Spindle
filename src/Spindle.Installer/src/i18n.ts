import type { Locale } from "./types";

export interface Copy {
  appName: string;
  desc: string;
  createShortcuts: string;
  installTo: string;
  updateTo: string;
  uninstallFrom: string;
  install: string;
  update: string;
  uninstall: string;
  cancel: string;
  close: string;
  launch: string;
  retry: string;
  back: string;
  copyLog: string;
  copied: string;
  changePathTitle: string;
  runningLauncher: string;
  missingPayload: string;
  stages: Record<string, string>;
  doneTitle: string;
  doneHint: string;
  errorTitle: string;
  uninstallDesc: string;
  removeAppData: string;
  uninstalling: string;
  uninstallDone: string;
  uninstallDeferred: string;
  minimize: string;
}

const ZH_CN: Copy = {
  appName: "Spindle",
  desc: "原神 PC 桌面启动器",
  createShortcuts: "创建桌面与开始菜单快捷方式",
  installTo: "将安装到",
  updateTo: "将更新到",
  uninstallFrom: "将从以下位置移除",
  install: "安装",
  update: "更新",
  uninstall: "卸载",
  cancel: "取消",
  close: "关闭",
  launch: "启动",
  retry: "重试",
  back: "返回",
  copyLog: "复制日志",
  copied: "已复制",
  changePathTitle: "更改安装位置",
  runningLauncher: "检测到 Spindle.exe 正在运行，请先关闭",
  missingPayload: "未找到内置离线安装包",
  stages: {
    verify: "校验离线安装包",
    extract: "解压部署 Spindle",
    finalize: "创建快捷方式与卸载项",
  },
  doneTitle: "安装完成",
  doneHint: "首次启动后可在设置中下载 Runtime。",
  errorTitle: "安装失败",
  uninstallDesc: "移除程序文件、快捷方式及卸载项。",
  removeAppData: "同时删除用户配置与账号数据",
  uninstalling: "正在卸载…",
  uninstallDone: "卸载完成",
  uninstallDeferred: "关闭窗口后将自动清理剩余目录。",
  minimize: "最小化",
};

const EN_US: Copy = {
  appName: "Spindle",
  desc: "Genshin PC desktop launcher",
  createShortcuts: "Create Desktop and Start Menu shortcuts",
  installTo: "Install to",
  updateTo: "Update to",
  uninstallFrom: "Remove from",
  install: "Install",
  update: "Update",
  uninstall: "Uninstall",
  cancel: "Cancel",
  close: "Close",
  launch: "Launch",
  retry: "Retry",
  back: "Back",
  copyLog: "Copy log",
  copied: "Copied",
  changePathTitle: "Change install location",
  runningLauncher: "Spindle.exe is running. Close it first.",
  missingPayload: "Embedded offline payload is missing.",
  stages: {
    verify: "Verify offline package",
    extract: "Extract Spindle files",
    finalize: "Create shortcuts and uninstall entry",
  },
  doneTitle: "Installation complete",
  doneHint: "Download Runtime inside Settings after launch.",
  errorTitle: "Installation failed",
  uninstallDesc: "Remove program files, shortcuts, and uninstall entry.",
  removeAppData: "Also remove user configs and accounts",
  uninstalling: "Removing…",
  uninstallDone: "Uninstall complete",
  uninstallDeferred: "Remaining files will be removed after closing.",
  minimize: "Minimize",
};

export function detectLocale(): Locale {
  if (typeof navigator === "undefined") return "zh-CN";
  return navigator.language.toLowerCase().startsWith("zh") ? "zh-CN" : "en-US";
}

export function getCopy(locale: Locale): Copy {
  return locale === "zh-CN" ? ZH_CN : EN_US;
}
