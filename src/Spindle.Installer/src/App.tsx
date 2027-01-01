import { useEffect, useMemo, useRef, useState } from "react";
import { Check, Pencil } from "lucide-react";
import spindleIcon from "./assets/spindle-icon.png";
import {
  getPreviewMode,
  installerCancel,
  installerInit,
  installerLaunchApp,
  installerPickDir,
  installerStart,
  installerUninstall,
  isTauriRuntime,
  listenLog,
  listenProgress,
  windowClose,
  windowMinimize,
} from "./api";
import { detectLocale, getCopy } from "./i18n";
import type {
  InstallProgressEvent,
  InstallResult,
  InstallerInitState,
  Locale,
  StageItem,
  ViewMode,
} from "./types";

function defaultStages(): StageItem[] {
  return [
    { id: "verify", status: "pending", detail: "" },
    { id: "extract", status: "pending", detail: "" },
    { id: "finalize", status: "pending", detail: "" },
  ];
}

export function App() {
  const [locale] = useState<Locale>(() => {
    const param = new URLSearchParams(window.location.search).get("lang");
    if (param === "en") return "en-US";
    if (param === "zh") return "zh-CN";
    return detectLocale();
  });
  const t = useMemo(() => getCopy(locale), [locale]);

  const [init, setInit] = useState<InstallerInitState | null>(null);
  const [view, setView] = useState<ViewMode>(() => {
    const p = getPreviewMode();
    if (p === "installing" || p === "done" || p === "error" || p === "uninstall") {
      return p;
    }
    return "welcome";
  });

  const [installDir, setInstallDir] = useState("C:\\Program Files\\Spindle");
  const [createShortcuts, setCreateShortcuts] = useState(true);
  const [removeAppData, setRemoveAppData] = useState(false);
  const [cancelling, setCancelling] = useState(false);
  const [uninstalling, setUninstalling] = useState(false);
  const [deferredCleanup, setDeferredCleanup] = useState(false);
  const [copiedLog, setCopiedLog] = useState(false);

  const [progress, setProgress] = useState<InstallProgressEvent>(() => ({
    phase: "extracting",
    stageId: "extract",
    message: "正在解压并部署 Spindle.exe…",
    percent: 62,
    indeterminate: false,
    stages: [
      { id: "verify", status: "done", detail: "v0.1.0" },
      { id: "extract", status: "active", detail: "" },
      { id: "finalize", status: "pending", detail: "" },
    ],
    timestampMs: Date.now(),
  }));

  const [installResult, setInstallResult] = useState<InstallResult | null>(() =>
    getPreviewMode() === "done"
      ? {
          installDir: "C:\\Program Files\\Spindle",
          launcherExe: "C:\\Program Files\\Spindle\\Spindle.exe",
          version: "0.1.0",
          appDataDir: "C:\\Users\\Demo\\AppData\\Roaming\\SpindleLauncher",
          shortcutsCreated: true,
          uninstallRegistered: true,
        }
      : null,
  );

  const [errorMsg, setErrorMsg] = useState<string>(() =>
    getPreviewMode() === "error" ? "内置离线包 SHA-256 校验失败，请重新下载安装包。" : "",
  );
  const [logs, setLogs] = useState<string[]>(() =>
    getPreviewMode() === "error"
      ? ["[error] 内置离线包校验失败", "[info] 目标路径：C:\\Program Files\\Spindle"]
      : [],
  );

  const logBoxRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    const themeParam = new URLSearchParams(window.location.search).get("theme");
    if (themeParam === "dark" || themeParam === "light") {
      document.documentElement.dataset.theme = themeParam;
    } else {
      delete document.documentElement.dataset.theme;
    }
  }, []);

  useEffect(() => {
    let active = true;
    void (async () => {
      const state = await installerInit();
      if (!active) return;
      setInit(state);
      setInstallDir(state.defaultInstallDir);
      if (!getPreviewMode() && state.mode === "uninstall") {
        setView("uninstall");
      }
    })();
    return () => {
      active = false;
    };
  }, []);

  useEffect(() => {
    let unsubP: (() => void) | undefined;
    let unsubL: (() => void) | undefined;
    void listenProgress((ev) => setProgress(ev)).then((fn) => {
      unsubP = fn;
    });
    void listenLog((line) => setLogs((prev) => [...prev.slice(-150), line])).then((fn) => {
      unsubL = fn;
    });
    return () => {
      unsubP?.();
      unsubL?.();
    };
  }, []);

  useEffect(() => {
    if (logBoxRef.current) {
      logBoxRef.current.scrollTop = logBoxRef.current.scrollHeight;
    }
  }, [logs]);

  const handleBrowse = async () => {
    const picked = await installerPickDir(installDir);
    if (picked) setInstallDir(picked);
  };

  const handleStart = async () => {
    setCancelling(false);
    setErrorMsg("");
    setLogs([]);
    setProgress({
      phase: "verifying",
      stageId: "verify",
      message: t.stages.verify,
      percent: 12,
      indeterminate: true,
      stages: defaultStages(),
      timestampMs: Date.now(),
    });
    setView("installing");
    try {
      const res = await installerStart({
        installDir: installDir.trim(),
        createShortcuts,
        registerUninstall: true,
      });
      setInstallResult(res);
      setView("done");
    } catch (err) {
      setErrorMsg(String(err));
      setView("error");
    }
  };

  const handleLaunch = async () => {
    if (installResult?.launcherExe) {
      await installerLaunchApp(installResult.launcherExe);
    }
    await windowClose();
  };

  const handleUninstall = async () => {
    const target = init?.existingInstallDir || installDir;
    if (!target) return;
    setUninstalling(true);
    setErrorMsg("");
    try {
      const res = await installerUninstall({
        installDir: target,
        removeAppData,
      });
      setDeferredCleanup(res.deferredSelfCleanup);
      setView("uninstall-done");
    } catch (err) {
      setErrorMsg(String(err));
    } finally {
      setUninstalling(false);
    }
  };

  const handleCopyLog = async () => {
    try {
      await navigator.clipboard.writeText(logs.join("\n"));
      setCopiedLog(true);
      setTimeout(() => setCopiedLog(false), 1500);
    } catch {
      // Ignore clipboard failures.
    }
  };

  const isUpdate = Boolean(init?.existingInstallDir);
  const inTauri = isTauriRuntime();
  const displayVer = init?.payloadVersion ?? init?.installerVersion ?? "0.1.0";
  const missingPayload = init !== null && !init.hasPayload && !getPreviewMode();
  const blocked = Boolean(init?.env.launcherRunning) || missingPayload;

  const mainClass = [
    "main",
    inTauri ? "is-tauri" : "",
    init?.micaApplied ? "is-mica" : "",
  ]
    .filter(Boolean)
    .join(" ");

  const shell = (
    <div className={mainClass} data-tauri-drag-region>
      <div className="controls">
        <button type="button" onClick={() => void windowMinimize()} aria-label={t.minimize}>
          <svg width="10" height="10" viewBox="0 0 10 10" aria-hidden="true">
            <line x1="0" y1="5" x2="10" y2="5" stroke="currentColor" strokeWidth="1.1" />
          </svg>
        </button>
        <button
          type="button"
          className="cont-close"
          onClick={() => void windowClose()}
          aria-label={t.close}
        >
          <svg width="10" height="10" viewBox="0 0 10 10" aria-hidden="true">
            <line x1="0.8" y1="0.8" x2="9.2" y2="9.2" stroke="currentColor" strokeWidth="1.15" />
            <line x1="9.2" y1="0.8" x2="0.8" y2="9.2" stroke="currentColor" strokeWidth="1.15" />
          </svg>
        </button>
      </div>

      <div className="content" data-tauri-drag-region>
        <div className="icon-col" data-tauri-drag-region>
          <img className="app-icon" src={spindleIcon} alt={t.appName} draggable={false} />
        </div>

        <div className="right" data-tauri-drag-region>
          {view === "welcome" && (
            <>
              <div className="title-row">
                <h1 className="title">{t.appName}</h1>
                <span className="ver">v{displayVer}</span>
              </div>
              <p className="desc">{t.desc}</p>

              {!isUpdate && (
                <div className="actions">
                  <label className="check-row">
                    <input
                      type="checkbox"
                      checked={createShortcuts}
                      onChange={(e) => setCreateShortcuts(e.target.checked)}
                    />
                    <span>{t.createShortcuts}</span>
                  </label>
                </div>
              )}

              <div className="more">
                <span className="more-label">{isUpdate ? t.updateTo : t.installTo}</span>
                <button
                  type="button"
                  className="path-link"
                  title={t.changePathTitle}
                  onClick={() => void handleBrowse()}
                >
                  <span className="path-text">{installDir}</span>
                  <Pencil size={11} />
                </button>
              </div>

              {init?.env.launcherRunning && (
                <div className="inline-warn">{t.runningLauncher}</div>
              )}
              {!init?.env.launcherRunning && missingPayload && (
                <div className="inline-warn">{t.missingPayload}</div>
              )}

              <div className="btn-bar">
                {isUpdate && (
                  <button type="button" className="btn" onClick={() => setView("uninstall")}>
                    {t.uninstall}
                  </button>
                )}
                <button
                  type="button"
                  className="btn btn-primary"
                  disabled={!installDir.trim() || blocked}
                  onClick={() => void handleStart()}
                >
                  {isUpdate ? t.update : t.install}
                </button>
              </div>
            </>
          )}

          {view === "installing" && (
            <>
              <div className="title-row">
                <h1 className="title">{t.appName}</h1>
                <span className="ver">v{displayVer}</span>
              </div>

              <div className="step-desc">
                {progress.stages.map((s) => (
                  <div key={s.id} className={`substep ${s.status}`}>
                    {s.status === "done" ? (
                      <span className="substep-check">
                        <Check size={14} strokeWidth={2.4} />
                      </span>
                    ) : s.status === "active" ? (
                      <span className="fluent-spinner" />
                    ) : (
                      <span className="substep-dot" />
                    )}
                    <span>{t.stages[s.id] ?? s.id}</span>
                  </div>
                ))}
              </div>

              <div className="current-status" role="status" aria-live="polite">
                {progress.message}
              </div>

              <div className="btn-bar">
                <button
                  type="button"
                  className="btn"
                  disabled={cancelling}
                  onClick={() => {
                    setCancelling(true);
                    void installerCancel();
                  }}
                >
                  {t.cancel}
                </button>
              </div>
            </>
          )}

          {view === "done" && (
            <>
              <div className="finish-row">
                <Check size={22} color="var(--ok)" strokeWidth={2.4} />
                <span>{t.doneTitle}</span>
              </div>
              <p className="finish-hint">{t.doneHint}</p>
              <div className="btn-bar">
                <button type="button" className="btn" onClick={() => void windowClose()}>
                  {t.close}
                </button>
                <button type="button" className="btn btn-primary" onClick={() => void handleLaunch()}>
                  {t.launch}
                </button>
              </div>
            </>
          )}

          {view === "error" && (
            <>
              <h1 className="title" style={{ fontSize: 19 }}>
                {t.errorTitle}
              </h1>
              <div className="err-text">{errorMsg || progress.message}</div>
              {logs.length > 0 && (
                <div className="log-box" ref={logBoxRef}>
                  {logs.map((l, i) => (
                    <div key={`${i}-${l.slice(0, 10)}`}>{l}</div>
                  ))}
                </div>
              )}
              <div className="btn-bar">
                {logs.length > 0 && (
                  <button type="button" className="btn" onClick={() => void handleCopyLog()}>
                    {copiedLog ? t.copied : t.copyLog}
                  </button>
                )}
                <button type="button" className="btn" onClick={() => setView("welcome")}>
                  {t.back}
                </button>
                <button type="button" className="btn btn-primary" onClick={() => void handleStart()}>
                  {t.retry}
                </button>
              </div>
            </>
          )}

          {view === "uninstall" && (
            <>
              <h1 className="title">{t.uninstall} {t.appName}</h1>
              <p className="desc">{t.uninstallDesc}</p>

              <div className="actions">
                <label className="check-row">
                  <input
                    type="checkbox"
                    checked={removeAppData}
                    onChange={(e) => setRemoveAppData(e.target.checked)}
                  />
                  <span>{t.removeAppData}</span>
                </label>
              </div>

              <div className="more">
                <span className="more-label">{t.uninstallFrom}</span>
                <span className="path-readonly">{init?.existingInstallDir || installDir}</span>
              </div>

              {errorMsg && <div className="inline-warn">{errorMsg}</div>}

              <div className="btn-bar">
                <button type="button" className="btn" onClick={() => setView("welcome")}>
                  {t.cancel}
                </button>
                <button
                  type="button"
                  className="btn btn-primary"
                  disabled={uninstalling}
                  onClick={() => void handleUninstall()}
                >
                  {uninstalling ? t.uninstalling : t.uninstall}
                </button>
              </div>
            </>
          )}

          {view === "uninstall-done" && (
            <>
              <div className="finish-row">
                <Check size={22} color="var(--ok)" strokeWidth={2.4} />
                <span>{t.uninstallDone}</span>
              </div>
              {deferredCleanup && <p className="finish-hint">{t.uninstallDeferred}</p>}
              <div className="btn-bar">
                <button type="button" className="btn btn-primary" onClick={() => void windowClose()}>
                  {t.close}
                </button>
              </div>
            </>
          )}
        </div>
      </div>

      {view === "installing" && (
        <progress
          className="progress-bar"
          aria-label={progress.message}
          max={100}
          value={progress.indeterminate ? undefined : Math.max(0, Math.min(100, progress.percent))}
        />
      )}
    </div>
  );

  return inTauri ? shell : <div className="preview-host">{shell}</div>;
}
