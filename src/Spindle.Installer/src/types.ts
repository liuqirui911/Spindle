export type Locale = "zh-CN" | "en-US";
export type ViewMode = "welcome" | "installing" | "done" | "error" | "uninstall" | "uninstall-done";

export interface EnvCheck {
  osName: string;
  osArch: string;
  isWindows11: boolean;
  webview2Version: string | null;
  webview2Ok: boolean;
  micaSupported: boolean;
  freeSpaceBytes: number | null;
  launcherRunning: boolean;
}

export interface InstallerInitState {
  installerVersion: string;
  payloadVersion: string | null;
  hasPayload: boolean;
  mode: "install" | "uninstall";
  defaultInstallDir: string;
  existingInstallDir: string | null;
  existingLauncherVersion: string | null;
  appDataDir: string;
  prefersDark: boolean;
  micaApplied: boolean;
  env: EnvCheck;
}

export interface InstallRequest {
  installDir: string;
  createShortcuts: boolean;
  registerUninstall: boolean;
}

export interface StageItem {
  id: string;
  status: "pending" | "active" | "done" | "error";
  detail: string;
}

export interface InstallProgressEvent {
  phase: "verifying" | "extracting" | "registering" | "done" | "cancelled" | "error";
  stageId: string;
  message: string;
  percent: number;
  indeterminate: boolean;
  stages: StageItem[];
  timestampMs: number;
}

export interface InstallResult {
  installDir: string;
  launcherExe: string;
  version: string;
  appDataDir: string;
  shortcutsCreated: boolean;
  uninstallRegistered: boolean;
}

export interface UninstallRequest {
  installDir: string;
  removeAppData: boolean;
}

export interface UninstallResult {
  installDir: string;
  removedAppData: boolean;
  deferredSelfCleanup: boolean;
}
