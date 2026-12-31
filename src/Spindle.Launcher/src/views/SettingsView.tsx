import { useEffect, useState } from 'react';
import { Check, Film, FolderOpen, RefreshCw, Search, Trash2 } from 'lucide-react';
import { BUILTIN_BACKGROUND } from '../assets/builtinBackground';
import { SpindleMark } from '../components/SpindleMark';
import type {
  BackgroundCacheStats,
  GameScanResult,
  LauncherPrefs,
  WorkspaceSnapshot,
} from '../types';
import { captureSpindleKey } from '../utils/keybind';

interface SettingsViewProps {
  snapshot: WorkspaceSnapshot;
  cacheStats: BackgroundCacheStats | null;
  gameScanning: boolean;
  scanResult: GameScanResult | null;
  onUpdatePrefs: (patch: Partial<LauncherPrefs>) => Promise<void>;
  onSaveLoaderConfig: (toggle: string, scale: number, hideUid: boolean) => Promise<void>;
  onPickRuntimeDir: () => void;
  onPickGameExe: () => void;
  onScanGameExe: () => void;
  onPickLocalFile: () => void;
  onPickSlideshowFolder: () => void;
  onClearBgCache: () => Promise<void>;
  onOpenFolder: (path: string) => void;
}

type Category = 'paths' | 'loader' | 'launch' | 'appearance' | 'about';

function formatMb(bytes: number): string {
  if (bytes >= 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
  if (bytes >= 1024) return `${Math.round(bytes / 1024)} KB`;
  return `${bytes} B`;
}

export function SettingsView({
  snapshot,
  cacheStats,
  gameScanning,
  scanResult,
  onUpdatePrefs,
  onSaveLoaderConfig,
  onPickRuntimeDir,
  onPickGameExe,
  onScanGameExe,
  onPickLocalFile,
  onPickSlideshowFolder,
  onClearBgCache,
  onOpenFolder,
}: SettingsViewProps) {
  const [category, setCategory] = useState<Category>('paths');
  const [capturing, setCapturing] = useState(false);
  const [extraArgsDraft, setExtraArgsDraft] = useState(snapshot.prefs.extraArgs);
  const [customApiDraft, setCustomApiDraft] = useState(
    snapshot.prefs.customBackgroundApiUrl ?? '',
  );

  useEffect(() => {
    setExtraArgsDraft(snapshot.prefs.extraArgs);
  }, [snapshot.prefs.extraArgs]);

  useEffect(() => {
    setCustomApiDraft(snapshot.prefs.customBackgroundApiUrl ?? '');
  }, [snapshot.prefs.customBackgroundApiUrl]);

  useEffect(() => {
    if (!capturing) return;
    const onKeyDown = (event: KeyboardEvent) => {
      event.preventDefault();
      event.stopPropagation();
      if (event.key === 'Escape') {
        setCapturing(false);
        return;
      }
      const mapped = captureSpindleKey(event);
      if (!mapped) return;
      void onSaveLoaderConfig(mapped, snapshot.loaderUi.scale, snapshot.loaderUi.hideUid);
      setCapturing(false);
    };
    window.addEventListener('keydown', onKeyDown, true);
    return () => window.removeEventListener('keydown', onKeyDown, true);
  }, [capturing, onSaveLoaderConfig, snapshot.loaderUi]);

  const categories: { id: Category; label: string }[] = [
    { id: 'paths', label: '路径与目标' },
    { id: 'loader', label: '加载器界面' },
    { id: 'launch', label: '启动行为' },
    { id: 'appearance', label: '外观' },
    { id: 'about', label: '关于' },
  ];

  return (
    <section className="curtain-page" aria-label="设置">
      <div className="page-header">
        <div className="page-title-group">
          <h1 className="page-title">设置</h1>
        </div>
      </div>

      <div className="settings-layout">
        <nav className="config-sidebar" aria-label="设置分类">
          {categories.map((c) => (
            <button
              key={c.id}
              type="button"
              className={`config-nav-btn${category === c.id ? ' active' : ''}`}
              onClick={() => setCategory(c.id)}
            >
              <span className="config-nav-title">{c.label}</span>
            </button>
          ))}
        </nav>

        <div className="field-list scroller" style={{ flex: 1, minHeight: 0 }}>
          {category === 'paths' ? (
            <>
              <div className="card" style={{ padding: '14px 16px', display: 'flex', flexDirection: 'column', gap: 10 }}>
                <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
                  <div>
                    <div className="field-label">Runtime 根目录</div>
                    <div className="field-hint">来源：{snapshot.runtimeRootSource}</div>
                  </div>
                  <div style={{ display: 'flex', gap: 8 }}>
                    <button type="button" className="btn-secondary" onClick={onPickRuntimeDir}>
                      选择目录
                    </button>
                    {snapshot.prefs.runtimeDir ? (
                      <button
                        type="button"
                        className="btn-ghost"
                        onClick={() => void onUpdatePrefs({ runtimeDir: null })}
                      >
                        自动
                      </button>
                    ) : null}
                  </div>
                </div>
                <div className="path-box" title={snapshot.runtimeRoot ?? undefined}>
                  {snapshot.runtimeRoot ?? '（未检测到）'}
                </div>
              </div>

              <div className="card" style={{ padding: '14px 16px', display: 'flex', flexDirection: 'column', gap: 10 }}>
                <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 10 }}>
                  <div>
                    <div className="field-label">目标游戏（YuanShen.exe）</div>
                    <div className="field-hint">来源：{snapshot.gameExeSource}</div>
                  </div>
                  <div style={{ display: 'flex', gap: 8 }}>
                    <button
                      type="button"
                      className="btn-secondary"
                      disabled={gameScanning}
                      onClick={onScanGameExe}
                    >
                      {gameScanning ? (
                        <RefreshCw size={13} className="spin" />
                      ) : (
                        <Search size={13} />
                      )}
                      <span>{gameScanning ? '查找中…' : '全盘查找'}</span>
                    </button>
                    <button type="button" className="btn-secondary" onClick={onPickGameExe}>
                      选择文件
                    </button>
                    {snapshot.prefs.gameExe ? (
                      <button
                        type="button"
                        className="btn-ghost"
                        onClick={() => void onUpdatePrefs({ gameExe: null })}
                      >
                        自动
                      </button>
                    ) : null}
                  </div>
                </div>
                <div className="path-box" title={snapshot.gameExe ?? undefined}>
                  {snapshot.gameExe ?? '（未检测到）'}
                </div>
                {scanResult ? (
                  <div className="scan-results-wrap">
                    <div className="scan-summary-line mono">
                      <span>
                        {scanResult.method === 'ntfs_mft'
                          ? 'NTFS MFT'
                          : scanResult.method === 'hybrid'
                            ? 'MFT + 目录扫描'
                            : '目录扫描'}
                        {' · '}
                        {scanResult.elapsedMs} ms
                        {' · '}
                        命中 {scanResult.candidates.length} 个
                      </span>
                      {scanResult.uacCancelled ? (
                        <span className="scan-warn">已取消提权，仅使用普通目录扫描</span>
                      ) : null}
                    </div>
                    {scanResult.candidates.length > 0 ? (
                      <div className="scan-candidate-list">
                        {scanResult.candidates.map((cand) => {
                          const isCurrent =
                            snapshot.gameExe?.toLowerCase() === cand.path.toLowerCase();
                          return (
                            <button
                              key={cand.path}
                              type="button"
                              className={`scan-candidate-row${isCurrent ? ' selected' : ''}`}
                              title={cand.path}
                              onClick={() => void onUpdatePrefs({ gameExe: cand.path })}
                            >
                              <span className="scan-candidate-path mono">{cand.path}</span>
                              <span className="scan-candidate-meta">
                                {cand.hasGameData ? (
                                  <span className="scan-badge ok">含 YuanShen_Data</span>
                                ) : (
                                  <span className="scan-badge">仅 exe</span>
                                )}
                                {isCurrent ? <Check size={13} color="#5fd1d3" /> : null}
                              </span>
                            </button>
                          );
                        })}
                      </div>
                    ) : null}
                  </div>
                ) : null}
              </div>

              <div className="card settings-row">
                <div className="field-info">
                  <div className="field-label">映射目录</div>
                  <div className="field-hint">
                    当前生效版本：{snapshot.activeMappingVersion ?? '无'}
                  </div>
                </div>
                <button
                  type="button"
                  className="btn-secondary"
                  disabled={!snapshot.runtimeRoot}
                  onClick={() =>
                    snapshot.runtimeRoot && onOpenFolder(`${snapshot.runtimeRoot}\\mappings`)
                  }
                >
                  <FolderOpen size={13} />
                  <span>打开</span>
                </button>
              </div>
            </>
          ) : category === 'loader' ? (
            <>
              <div className="card settings-row">
                <div className="field-info">
                  <div className="field-label">游戏内呼出键</div>
                  <div className="field-hint">写入 loader_ui.txt · Ctrl+Home 为永久兜底</div>
                </div>
                <button
                  type="button"
                  className={`keycap-btn${capturing ? ' capturing' : ''}`}
                  onClick={() => setCapturing((v) => !v)}
                  onContextMenu={(e) => {
                    e.preventDefault();
                    void onSaveLoaderConfig('PAUSE', snapshot.loaderUi.scale, snapshot.loaderUi.hideUid);
                  }}
                >
                  {capturing ? '按键中…' : snapshot.loaderUi.toggle}
                </button>
              </div>

              <div className="card settings-row">
                <div className="field-info">
                  <div className="field-label">叠加界面缩放</div>
                  <div className="field-hint">65–100%（默认 85%）</div>
                </div>
                <div className="field-control">
                  <input
                    type="range"
                    className="spindle-slider"
                    min={65}
                    max={100}
                    step={1}
                    value={snapshot.loaderUi.scale}
                    style={
                      {
                        '--slider-progress': `${((snapshot.loaderUi.scale - 65) / 35) * 100}%`,
                      } as React.CSSProperties
                    }
                    onChange={(e) =>
                      void onSaveLoaderConfig(
                        snapshot.loaderUi.toggle,
                        Number(e.target.value),
                        snapshot.loaderUi.hideUid,
                      )
                    }
                  />
                  <span className="value-readout">{snapshot.loaderUi.scale}%</span>
                </div>
              </div>

              <div className="card settings-row">
                <div className="field-info">
                  <div className="field-label">隐藏游戏 UID</div>
                  <div className="field-hint">清空右下角 HUD 的 UID 文本网格，保留原有布局</div>
                </div>
                <label className="switch-wrap">
                  <input
                    type="checkbox"
                    role="switch"
                    className="switch-input"
                    checked={snapshot.loaderUi.hideUid}
                    onChange={(e) =>
                      void onSaveLoaderConfig(
                        snapshot.loaderUi.toggle,
                        snapshot.loaderUi.scale,
                        e.target.checked,
                      )
                    }
                  />
                  <span className="switch-track" />
                </label>
              </div>
            </>
          ) : category === 'launch' ? (
            <>
              <div className="card settings-row">
                <div className="field-info">
                  <div className="field-label">默认启用注入</div>
                  <div className="field-hint">关闭后主页主按钮切换为启动游戏</div>
                </div>
                <label className="switch-wrap">
                  <input
                    type="checkbox"
                    role="switch"
                    className="switch-input"
                    checked={snapshot.prefs.injectEnabled}
                    onChange={(e) => void onUpdatePrefs({ injectEnabled: e.target.checked })}
                  />
                  <span className="switch-track" />
                </label>
              </div>

              <div className="card settings-row">
                <div className="field-info">
                  <div className="field-label">注入超时时间</div>
                  <div className="field-hint">写入 launch.request.json 的 timeoutMs</div>
                </div>
                <select
                  className="native-select mono"
                  value={snapshot.prefs.timeoutMs}
                  onChange={(e) => void onUpdatePrefs({ timeoutMs: Number(e.target.value) })}
                >
                  <option value={15000}>15000 ms</option>
                  <option value={30000}>30000 ms</option>
                  <option value={45000}>45000 ms</option>
                  <option value={60000}>60000 ms</option>
                </select>
              </div>

              <div className="card settings-row">
                <div className="field-info">
                  <div className="field-label">启动后最小化窗口</div>
                  <div className="field-hint">注入成功或启动游戏后自动最小化，关闭游戏后自动还原窗口</div>
                </div>
                <label className="switch-wrap">
                  <input
                    type="checkbox"
                    role="switch"
                    className="switch-input"
                    checked={snapshot.prefs.minimizeOnLaunch}
                    onChange={(e) => void onUpdatePrefs({ minimizeOnLaunch: e.target.checked })}
                  />
                  <span className="switch-track" />
                </label>
              </div>

              <div className="card settings-row">
                <div className="field-info">
                  <div className="field-label">附加启动参数</div>
                  <div className="field-hint">传递给 YuanShen.exe 的命令行参数</div>
                </div>
                <input
                  type="text"
                  className="input-box mono"
                  style={{ width: 240 }}
                  placeholder="例如：-popupwindow"
                  value={extraArgsDraft}
                  onChange={(e) => setExtraArgsDraft(e.target.value)}
                  onBlur={() => {
                    if (extraArgsDraft !== snapshot.prefs.extraArgs) {
                      void onUpdatePrefs({ extraArgs: extraArgsDraft });
                    }
                  }}
                  onKeyDown={(e) => {
                    if (e.key === 'Enter') {
                      e.preventDefault();
                      if (e.nativeEvent.isComposing || e.keyCode === 229) return;
                      void onUpdatePrefs({ extraArgs: extraArgsDraft });
                    }
                  }}
                />
              </div>
            </>
          ) : category === 'appearance' ? (
            <>
              <div className="card settings-row">
                <div className="field-info">
                  <div className="field-label">默认展开左侧导航栏</div>
                  <div className="field-hint">展开后同时显示文字标签</div>
                </div>
                <label className="switch-wrap">
                  <input
                    type="checkbox"
                    role="switch"
                    className="switch-input"
                    checked={snapshot.prefs.railExpanded}
                    onChange={(e) => void onUpdatePrefs({ railExpanded: e.target.checked })}
                  />
                  <span className="switch-track" />
                </label>
              </div>

              <div className="card settings-row">
                <div className="field-info">
                  <div className="field-label">内页幕布不透明度</div>
                  <div className="field-hint">调整非主页背景遮罩的通透程度</div>
                </div>
                <select
                  className="native-select"
                  value={snapshot.prefs.curtainOpacity}
                  onChange={(e) => void onUpdatePrefs({ curtainOpacity: e.target.value })}
                >
                  <option value="soft">柔和</option>
                  <option value="standard">标准</option>
                  <option value="solid">高不透明</option>
                </select>
              </div>

              <div className="card settings-row">
                <div className="field-info">
                  <div className="field-label">允许视频背景</div>
                  <div className="field-hint">关闭后动态视频背景将回退显示静态封面图</div>
                </div>
                <label className="switch-wrap">
                  <input
                    type="checkbox"
                    role="switch"
                    className="switch-input"
                    checked={snapshot.prefs.allowVideoBackground}
                    onChange={(e) =>
                      void onUpdatePrefs({ allowVideoBackground: e.target.checked })
                    }
                  />
                  <span className="switch-track" />
                </label>
              </div>

              <div className="card" style={{ padding: '14px 16px', display: 'flex', flexDirection: 'column', gap: 10 }}>
                <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
                  <div className="field-label">主页内置壁纸</div>
                  <button type="button" className="btn-secondary" onClick={onPickLocalFile}>
                    选择本地图片 / 视频…
                  </button>
                </div>
                <button
                  type="button"
                  className={`wp-option${snapshot.prefs.backgroundSource === 'builtin' ? ' selected' : ''}`}
                  style={{ height: 108, width: 240 }}
                  onClick={() =>
                    void onUpdatePrefs({
                      backgroundSource: 'builtin',
                      wallpaperId: BUILTIN_BACKGROUND.id,
                    })
                  }
                >
                  <img src={BUILTIN_BACKGROUND.posterSrc} alt={BUILTIN_BACKGROUND.label} />
                  <span className="media-badge" style={{ top: 6, bottom: 'auto', left: 6 }}>
                    <Film size={10} />
                    <span>{snapshot.prefs.allowVideoBackground ? '视频' : '静帧'}</span>
                  </span>
                  <span className="wp-option-label">
                    <span>{BUILTIN_BACKGROUND.label}</span>
                    {snapshot.prefs.backgroundSource === 'builtin' ? (
                      <Check size={13} color="#5fd1d3" />
                    ) : null}
                  </span>
                </button>
              </div>

              <div className="card" style={{ padding: '14px 16px', display: 'flex', flexDirection: 'column', gap: 10 }}>
                <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
                  <div>
                    <div className="field-label">Bing 每日壁纸</div>
                    <div className="field-hint">仅在手动开启后联网；预缓存至 BingBackground/next.img</div>
                  </div>
                  <label className="switch-wrap">
                    <input
                      type="checkbox"
                      role="switch"
                      className="switch-input"
                      checked={snapshot.prefs.isBingBackgroundEnabled}
                      onChange={(e) =>
                        void onUpdatePrefs({ isBingBackgroundEnabled: e.target.checked })
                      }
                    />
                    <span className="switch-track" />
                  </label>
                </div>
                <div style={{ display: 'flex', gap: 10, flexWrap: 'wrap' }}>
                  <select
                    className="native-select"
                    aria-label="Bing 模式"
                    value={snapshot.prefs.bingMode}
                    onChange={(e) => void onUpdatePrefs({ bingMode: e.target.value })}
                  >
                    <option value="official">当期 8 日（官方接口）</option>
                    <option value="random">历史随机（镜像接口）</option>
                  </select>
                  <select
                    className="native-select mono"
                    aria-label="Bing 区域"
                    value={snapshot.prefs.bingLocale}
                    onChange={(e) => void onUpdatePrefs({ bingLocale: e.target.value })}
                  >
                    <option value="zh-CN">zh-CN</option>
                    <option value="en-US">en-US</option>
                    <option value="ja-JP">ja-JP</option>
                  </select>
                </div>
              </div>

              <div className="card" style={{ padding: '14px 16px', display: 'flex', flexDirection: 'column', gap: 10 }}>
                <div className="field-label">米哈游 / HoYoverse 官方启动器背景</div>
                <div style={{ display: 'flex', gap: 10, flexWrap: 'wrap', alignItems: 'center' }}>
                  <select
                    className="native-select"
                    aria-label="官方背景服区"
                    value={snapshot.prefs.hoyoverseRegion}
                    onChange={(e) => void onUpdatePrefs({ hoyoverseRegion: e.target.value })}
                  >
                    <option value="cn">国服（miHoYo）</option>
                    <option value="global">国际服（HoYoverse）</option>
                  </select>
                  {snapshot.prefs.hoyoverseRegion === 'global' ? (
                    <select
                      className="native-select mono"
                      aria-label="国际服语言"
                      value={snapshot.prefs.hoyoverseLanguage}
                      onChange={(e) => void onUpdatePrefs({ hoyoverseLanguage: e.target.value })}
                    >
                      <option value="zh-cn">zh-cn</option>
                      <option value="zh-tw">zh-tw</option>
                      <option value="en-us">en-us</option>
                      <option value="ja-jp">ja-jp</option>
                      <option value="ko-kr">ko-kr</option>
                    </select>
                  ) : null}
                </div>
                <div style={{ display: 'flex', flexDirection: 'column', gap: 4 }}>
                  <div className="field-hint">自定义背景 API URL（留空使用官方默认）</div>
                  <input
                    type="text"
                    className="input-box mono"
                    placeholder="https://..."
                    value={customApiDraft}
                    onChange={(e) => setCustomApiDraft(e.target.value)}
                    onBlur={() => {
                      const trimmed = customApiDraft.trim();
                      const next = trimmed || null;
                      if (next !== snapshot.prefs.customBackgroundApiUrl) {
                        void onUpdatePrefs({ customBackgroundApiUrl: next });
                      }
                    }}
                    onKeyDown={(e) => {
                      if (e.key === 'Enter') {
                        e.preventDefault();
                        if (e.nativeEvent.isComposing || e.keyCode === 229) return;
                        void onUpdatePrefs({
                          customBackgroundApiUrl: customApiDraft.trim() || null,
                        });
                      }
                    }}
                  />
                </div>
                {snapshot.prefs.backgroundJsonHash ? (
                  <div className="field-hint mono">
                    MD5: {snapshot.prefs.backgroundJsonHash}
                  </div>
                ) : null}
              </div>

              <div className="card" style={{ padding: '14px 16px', display: 'flex', flexDirection: 'column', gap: 10 }}>
                <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
                  <div>
                    <div className="field-label">本地文件夹幻灯片</div>
                    <div className="field-hint">自动轮播指定文件夹内的图片与视频</div>
                  </div>
                  <div style={{ display: 'flex', gap: 8 }}>
                    <button type="button" className="btn-secondary" onClick={onPickSlideshowFolder}>
                      选择文件夹
                    </button>
                    {snapshot.prefs.backgroundSlideshowFolder ? (
                      <button
                        type="button"
                        className="btn-ghost"
                        onClick={() =>
                          void onUpdatePrefs({
                            backgroundSlideshowFolder: null,
                            backgroundSource:
                              snapshot.prefs.backgroundSource === 'local_slideshow'
                                ? 'builtin'
                                : snapshot.prefs.backgroundSource,
                          })
                        }
                      >
                        清除
                      </button>
                    ) : null}
                  </div>
                </div>
                <div className="path-box" title={snapshot.prefs.backgroundSlideshowFolder ?? undefined}>
                  {snapshot.prefs.backgroundSlideshowFolder ?? '（未选择）'}
                </div>
                <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between' }}>
                  <span className="field-hint">轮换间隔</span>
                  <select
                    className="native-select"
                    aria-label="幻灯片轮换间隔"
                    value={snapshot.prefs.slideshowIntervalSec}
                    onChange={(e) =>
                      void onUpdatePrefs({ slideshowIntervalSec: Number(e.target.value) })
                    }
                  >
                    <option value={10}>10 秒</option>
                    <option value={30}>30 秒</option>
                    <option value={60}>1 分钟</option>
                    <option value={300}>5 分钟</option>
                    <option value={0}>仅手动切换</option>
                  </select>
                </div>
              </div>

              <div className="card settings-row">
                <div className="field-info">
                  <div className="field-label">背景缓存</div>
                  <div className="field-hint mono">
                    Bing {formatMb(cacheStats?.bingBytes ?? 0)} · 官方{' '}
                    {formatMb(cacheStats?.hoyoverseBytes ?? 0)}
                  </div>
                </div>
                <div style={{ display: 'flex', gap: 8 }}>
                  <button
                    type="button"
                    className="btn-secondary"
                    disabled={!cacheStats?.cacheRoot}
                    onClick={() => cacheStats?.cacheRoot && onOpenFolder(cacheStats.cacheRoot)}
                  >
                    <FolderOpen size={13} />
                    <span>打开目录</span>
                  </button>
                  <button
                    type="button"
                    className="btn-secondary"
                    onClick={() => void onClearBgCache()}
                  >
                    <Trash2 size={13} />
                    <span>清理缓存</span>
                  </button>
                </div>
              </div>
            </>
          ) : (
            <div className="card" style={{ padding: '18px 20px', display: 'flex', flexDirection: 'column', gap: 14 }}>
              <div style={{ display: 'flex', alignItems: 'center', gap: 12 }}>
                <SpindleMark size={32} />
                <div>
                  <div style={{ fontSize: 16, fontWeight: 600 }}>Spindle Launcher</div>
                  <div className="mono" style={{ fontSize: 11.5, color: 'var(--text-tertiary)' }}>
                    v0.1.0 · Tauri v2 + React + TypeScript
                  </div>
                </div>
              </div>
              <div style={{ fontSize: 12.5, color: 'var(--text-secondary)', lineHeight: 1.6 }}>
                桌面启动器与 Runtime 完全通过外部进程与配置文件解耦：启动器本身位于
                <span className="mono"> src/Spindle.Launcher/</span>，适用 <strong>MIT License</strong>；
                游戏内 <span className="mono">Spindle Runtime</span> 与{' '}
                <span className="mono">mappings/</span> 单独适用 <strong>GNU AGPL v3.0</strong>。
              </div>
            </div>
          )}
        </div>
      </div>
    </section>
  );
}
