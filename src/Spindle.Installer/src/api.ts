import type {
  InstallProgressEvent,
  InstallRequest,
  InstallResult,
  InstallerInitState,
  UninstallRequest,
  UninstallResult,
} from "./types";

declare global {
  interface Window {
    __TAURI_INTERNALS__?: unknown;
  }
}

export function isTauriRuntime(): boolean {
  return typeof window !== "undefined" && Boolean(window.__TAURI_INTERNALS__);
}

export function getPreviewMode(): string | null {
  if (typeof window === "undefined") return null;
  return new URLSearchParams(window.location.search).get("preview");
}

const PREVIEW_INIT: InstallerInitState = {
  installerVersion: "0.1.0",
  payloadVersion: "0.1.0",
  hasPayload: true,
  mode: "install",
  defaultInstallDir: "C:\\Program Files\\Spindle",
  existingInstallDir: null,
  existingLauncherVersion: null,
  appDataDir: "C:\\Users\\Demo\\AppData\\Roaming\\SpindleLauncher",
  prefersDark: true,
  micaApplied: false,
  env: {
    osName: "Windows 11 (Build 26100)",
    osArch: "x86_64",
    isWindows11: true,
    webview2Version: "132.0.2957.127",
    webview2Ok: true,
    micaSupported: true,
    freeSpaceBytes: 128 * 1024 * 1024 * 1024,
    launcherRunning: false,
  },
};

export async function installerInit(): Promise<InstallerInitState> {
  if (!isTauriRuntime()) {
    if (getPreviewMode() === "uninstall") {
      return {
        ...PREVIEW_INIT,
        mode: "uninstall",
        existingInstallDir: "C:\\Program Files\\Spindle",
        existingLauncherVersion: "0.1.0",
      };
    }
    return PREVIEW_INIT;
  }
  const { invoke } = await import("@tauri-apps/api/core");
  return invoke<InstallerInitState>("installer_init");
}

export async function installerPickDir(initial?: string): Promise<string | null> {
  if (!isTauriRuntime()) return "D:\\Program Files\\Spindle";
  const { invoke } = await import("@tauri-apps/api/core");
  return invoke<string | null>("installer_pick_dir", { initial: initial || null });
}

export async function installerStart(req: InstallRequest): Promise<InstallResult> {
  if (!isTauriRuntime()) {
    await new Promise((r) => setTimeout(r, 1200));
    return {
      installDir: req.installDir,
      launcherExe: `${req.installDir}\\Spindle.exe`,
      version: "0.1.0",
      appDataDir: PREVIEW_INIT.appDataDir,
      shortcutsCreated: req.createShortcuts,
      uninstallRegistered: req.registerUninstall,
    };
  }
  const { invoke } = await import("@tauri-apps/api/core");
  return invoke<InstallResult>("installer_start", { req });
}

export async function installerCancel(): Promise<boolean> {
  if (!isTauriRuntime()) return true;
  const { invoke } = await import("@tauri-apps/api/core");
  return invoke<boolean>("installer_cancel");
}

export async function installerUninstall(req: UninstallRequest): Promise<UninstallResult> {
  if (!isTauriRuntime()) {
    await new Promise((r) => setTimeout(r, 600));
    return {
      installDir: req.installDir,
      removedAppData: req.removeAppData,
      deferredSelfCleanup: false,
    };
  }
  const { invoke } = await import("@tauri-apps/api/core");
  return invoke<UninstallResult>("installer_uninstall", { req });
}

export async function installerLaunchApp(exePath: string): Promise<void> {
  if (!isTauriRuntime()) return;
  const { invoke } = await import("@tauri-apps/api/core");
  await invoke("installer_launch_app", { exePath });
}

export async function windowMinimize(): Promise<void> {
  if (!isTauriRuntime()) return;
  const { invoke } = await import("@tauri-apps/api/core");
  await invoke("window_minimize");
}

export async function windowClose(): Promise<void> {
  if (!isTauriRuntime()) return;
  const { invoke } = await import("@tauri-apps/api/core");
  await invoke("window_close");
}

export async function listenProgress(
  handler: (event: InstallProgressEvent) => void,
): Promise<() => void> {
  if (!isTauriRuntime()) return () => {};
  const { listen } = await import("@tauri-apps/api/event");
  return listen<InstallProgressEvent>("spindle://installer-progress", (e) => handler(e.payload));
}

export async function listenLog(handler: (line: string) => void): Promise<() => void> {
  if (!isTauriRuntime()) return () => {};
  const { listen } = await import("@tauri-apps/api/event");
  return listen<string>("spindle://installer-log", (e) => handler(e.payload));
}
