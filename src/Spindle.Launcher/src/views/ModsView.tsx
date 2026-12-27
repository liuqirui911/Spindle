import { useEffect, useMemo, useState } from 'react';
import { FolderOpen, RotateCcw, Search, SlidersHorizontal } from 'lucide-react';
import type { ModRecord, ModUiField, WorkspaceSnapshot } from '../types';
import { captureSpindleKey } from '../utils/keybind';

interface ModsViewProps {
  snapshot: WorkspaceSnapshot;
  initialTab?: string;
  onSaveModConfig: (modId: string, values: Record<string, string>) => Promise<void>;
  onResetModConfig: (modId: string) => Promise<void>;
  onSaveLoaderConfig: (toggle: string, scale: number, hideUid: boolean) => Promise<void>;
  onOpenFolder: (path: string) => void;
}

const LOADER_TARGET_ID = '__loader__';

function formatBytes(bytes: number): string {
  if (bytes >= 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
  if (bytes >= 1024) return `${Math.round(bytes / 1024)} KB`;
  return `${bytes} B`;
}

function isTruthyValue(v: string | undefined): boolean {
  if (!v) return false;
  return ['1', 'true', 'on', 'yes'].includes(v.trim().toLowerCase());
}

interface NumericFieldControlProps {
  field: ModUiField;
  value: string;
  onCommit: (nextVal: string) => void;
}

function NumericFieldControl({ field, value, onCommit }: NumericFieldControlProps) {
  const min = field.min ?? 0;
  const max = field.max ?? 100;
  const step = field.step ?? (field.type === 'int' ? 1 : 0.1);
  const numeric = Number.isFinite(Number(value)) ? Number(value) : Number(field.default ?? min);
  const clamped = Math.min(max, Math.max(min, numeric));
  const [draft, setDraft] = useState(String(clamped));
  const [editing, setEditing] = useState(false);

  useEffect(() => {
    if (!editing) setDraft(value);
  }, [value, editing]);

  const progressPct = max > min ? ((clamped - min) / (max - min)) * 100 : 0;

  const commitDraft = () => {
    setEditing(false);
    const parsed = Number(draft.trim());
    if (!Number.isFinite(parsed)) {
      setDraft(value);
      return;
    }
    const bounded = Math.min(max, Math.max(min, parsed));
    const formatted =
      field.type === 'int' ? String(Math.round(bounded)) : String(Number(bounded.toFixed(3)));
    setDraft(formatted);
    if (formatted !== value) onCommit(formatted);
  };

  return (
    <div className="field-control">
      <input
        type="range"
        className="spindle-slider"
        min={min}
        max={max}
        step={step}
        value={clamped}
        aria-label={field.label}
        aria-valuetext={`${clamped}${field.unit ?? ''}`}
        style={
          {
            '--attr-min': min,
            '--attr-max': max,
            '--control-value': clamped,
            '--slider-progress': `${Math.max(0, Math.min(100, progressPct))}%`,
          } as React.CSSProperties
        }
        onChange={(e) => {
          const v = e.target.value;
          setDraft(v);
          onCommit(v);
        }}
      />
      {editing ? (
        <input
          type="text"
          className="value-edit-input"
          value={draft}
          autoFocus
          aria-label={`${field.label}数值`}
          onChange={(e) => setDraft(e.target.value)}
          onBlur={commitDraft}
          onKeyDown={(e) => {
            if (e.key === 'Enter') {
              e.preventDefault();
              if (e.nativeEvent.isComposing || e.keyCode === 229) return;
              commitDraft();
            } else if (e.key === 'Escape') {
              setDraft(value);
              setEditing(false);
            }
          }}
        />
      ) : (
        <button
          type="button"
          className="value-readout"
          title="点击直接输入精确值"
          onClick={() => {
            setDraft(value);
            setEditing(true);
          }}
        >
          <span>{value}</span>
          {field.unit ? <span style={{ color: 'var(--text-tertiary)' }}>{field.unit}</span> : null}
        </button>
      )}
    </div>
  );
}

interface StringFieldControlProps {
  label: string;
  value: string;
  onCommit: (nextVal: string) => void;
}

function StringFieldControl({ label, value, onCommit }: StringFieldControlProps) {
  const [draft, setDraft] = useState(value);
  useEffect(() => {
    setDraft(value);
  }, [value]);

  const commit = () => {
    if (draft !== value) onCommit(draft);
  };

  return (
    <input
      type="text"
      className="input-box"
      style={{ width: 196 }}
      value={draft}
      aria-label={label}
      onChange={(e) => setDraft(e.target.value)}
      onBlur={commit}
      onKeyDown={(e) => {
        if (e.key === 'Enter') {
          e.preventDefault();
          if (e.nativeEvent.isComposing || e.keyCode === 229) return;
          commit();
        } else if (e.key === 'Escape') {
          setDraft(value);
          (e.target as HTMLInputElement).blur();
        }
      }}
    />
  );
}

export function ModsView({
  snapshot,
  initialTab,
  onSaveModConfig,
  onResetModConfig,
  onSaveLoaderConfig,
  onOpenFolder,
}: ModsViewProps) {
  const [tab, setTab] = useState<'list' | 'config'>(initialTab === 'config' ? 'config' : 'list');
  const [modQuery, setModQuery] = useState('');
  const [fieldQuery, setFieldQuery] = useState('');
  const [selectedTarget, setSelectedTarget] = useState<string>(LOADER_TARGET_ID);
  const [capturingKey, setCapturingKey] = useState<string | null>(null);

  const configurableMods = useMemo(
    () => snapshot.mods.filter((m): m is ModRecord & { uiSchema: NonNullable<ModRecord['uiSchema']> } => m.uiSchema !== null),
    [snapshot.mods],
  );

  useEffect(() => {
    if (initialTab === 'config') setTab('config');
    else if (initialTab === 'list') setTab('list');
  }, [initialTab]);

  useEffect(() => {
    if (selectedTarget === LOADER_TARGET_ID) return;
    if (!configurableMods.some((m) => m.id === selectedTarget)) {
      setSelectedTarget(configurableMods[0]?.id ?? LOADER_TARGET_ID);
    }
  }, [configurableMods, selectedTarget]);

  useEffect(() => {
    if (configurableMods.length > 0 && selectedTarget === LOADER_TARGET_ID && !capturingKey) {
      setSelectedTarget(configurableMods[0].id);
    }
  }, [configurableMods.length]);

  const activeMod = configurableMods.find((m) => m.id === selectedTarget) ?? null;

  useEffect(() => {
    if (!capturingKey) return;
    const onKeyDown = (event: KeyboardEvent) => {
      event.preventDefault();
      event.stopPropagation();
      if (event.key === 'Escape') {
        setCapturingKey(null);
        return;
      }
      const mapped = captureSpindleKey(event);
      if (!mapped) return;
      if (capturingKey === '__loader_toggle__') {
        void onSaveLoaderConfig(mapped, snapshot.loaderUi.scale, snapshot.loaderUi.hideUid);
      } else if (activeMod) {
        void onSaveModConfig(activeMod.id, { [capturingKey]: mapped });
      }
      setCapturingKey(null);
    };
    window.addEventListener('keydown', onKeyDown, true);
    return () => window.removeEventListener('keydown', onKeyDown, true);
  }, [capturingKey, activeMod, onSaveModConfig, onSaveLoaderConfig, snapshot.loaderUi]);

  const filteredMods = useMemo(() => {
    const q = modQuery.trim().toLowerCase();
    if (!q) return snapshot.mods;
    return snapshot.mods.filter(
      (m) =>
        m.id.toLowerCase().includes(q) ||
        m.dirName.toLowerCase().includes(q) ||
        (m.uiSchema?.title.toLowerCase().includes(q) ?? false) ||
        (m.uiSchema?.description.toLowerCase().includes(q) ?? false),
    );
  }, [snapshot.mods, modQuery]);

  const filteredFields = useMemo(() => {
    if (!activeMod) return [];
    const q = fieldQuery.trim().toLowerCase();
    if (!q) return activeMod.uiSchema.fields;
    return activeMod.uiSchema.fields.filter(
      (f) =>
        f.label.toLowerCase().includes(q) ||
        f.key.toLowerCase().includes(q) ||
        (f.hint?.toLowerCase().includes(q) ?? false),
    );
  }, [activeMod, fieldQuery]);

  const missingCount = snapshot.mods.filter((m) => !m.dllExists).length;

  return (
    <section className="curtain-page" aria-label="模组">
      <div className="page-header">
        <div className="page-title-group">
          <h1 className="page-title">模组</h1>
          <span className="page-count tabular">
            {snapshot.mods.length} 个随包模组
            {missingCount > 0 ? ` · ${missingCount} 个缺失` : ''}
          </span>
        </div>
        <div className="pivot" role="tablist">
          <button
            type="button"
            role="tab"
            aria-selected={tab === 'list'}
            className={`pivot-btn${tab === 'list' ? ' active' : ''}`}
            onClick={() => setTab('list')}
          >
            模组列表
          </button>
          <button
            type="button"
            role="tab"
            aria-selected={tab === 'config'}
            className={`pivot-btn${tab === 'config' ? ' active' : ''}`}
            onClick={() => setTab('config')}
          >
            参数配置
          </button>
        </div>
      </div>

      {tab === 'list' ? (
        <>
          <div className="mods-toolbar">
            <div className="search-wrap">
              <Search />
              <input
                type="search"
                className="input-box"
                placeholder="搜索模组名称或 ID…"
                value={modQuery}
                onChange={(e) => setModQuery(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === 'Enter' && (e.nativeEvent.isComposing || e.keyCode === 229)) {
                    e.preventDefault();
                  }
                }}
              />
            </div>
            <span style={{ fontSize: 11.5, color: 'var(--text-tertiary)' }}>
              修改配置后由 Runtime 在游戏内自动热重载
            </span>
          </div>

          <div className="scroller" style={{ flex: 1, minHeight: 0 }}>
            <div className="mods-grid">
              {filteredMods.map((mod) => (
                <article key={mod.id} className="card mod-card">
                  <div className="mod-card-head">
                    <div style={{ minWidth: 0 }}>
                      <div className="mod-name-row">
                        <span className="mod-title">{mod.uiSchema?.title ?? mod.dirName}</span>
                        <span className="tag mono">v{mod.version}</span>
                        <span className={`tag ${mod.dllExists ? 'ok' : 'err'}`}>
                          {mod.dllExists ? formatBytes(mod.dllSizeBytes) : 'DLL 缺失'}
                        </span>
                      </div>
                      <div className="mod-id">{mod.id}</div>
                    </div>
                  </div>
                  <div className="mod-desc">
                    {mod.uiSchema?.description ?? '无界面配置项，加载后自动生效。'}
                  </div>
                  <div className="mod-meta-row">
                    {Object.entries(mod.dependencies).map(([dep, ver]) => (
                      <span key={dep} className="tag mono">
                        {dep} {ver}
                      </span>
                    ))}
                    {mod.uiSchema ? (
                      <span className="tag tabular">{mod.uiSchema.fields.length} 项参数</span>
                    ) : null}
                  </div>
                  <div className="mod-actions">
                    <button
                      type="button"
                      className="btn-ghost"
                      onClick={() => onOpenFolder(mod.modDir)}
                    >
                      <FolderOpen size={13} />
                      <span>目录</span>
                    </button>
                    {mod.uiSchema ? (
                      <button
                        type="button"
                        className="btn-secondary"
                        onClick={() => {
                          setSelectedTarget(mod.id);
                          setFieldQuery('');
                          setTab('config');
                        }}
                      >
                        <SlidersHorizontal size={13} />
                        <span>编辑配置</span>
                      </button>
                    ) : null}
                  </div>
                </article>
              ))}
            </div>
            {filteredMods.length === 0 ? (
              <div className="empty-state">未找到匹配的模组</div>
            ) : null}
          </div>
        </>
      ) : (
        <div className="config-split">
          <nav className="config-sidebar scroller" aria-label="配置页列表">
            {configurableMods.map((mod) => (
              <button
                key={mod.id}
                type="button"
                className={`config-nav-btn${selectedTarget === mod.id ? ' active' : ''}`}
                onClick={() => {
                  setSelectedTarget(mod.id);
                  setFieldQuery('');
                  setCapturingKey(null);
                }}
              >
                <span className="config-nav-title">{mod.uiSchema.title}</span>
                <span className="config-nav-sub mono">
                  {mod.uiSchema.configFile} · {mod.uiSchema.fields.length} 项
                </span>
              </button>
            ))}
            <div className="nav-divider" />
            <button
              type="button"
              className={`config-nav-btn${selectedTarget === LOADER_TARGET_ID ? ' active' : ''}`}
              onClick={() => {
                setSelectedTarget(LOADER_TARGET_ID);
                setFieldQuery('');
                setCapturingKey(null);
              }}
            >
              <span className="config-nav-title">加载器界面</span>
              <span className="config-nav-sub mono">loader_ui.txt · 3 项</span>
            </button>
          </nav>

          <div className="config-panel">
            {selectedTarget === LOADER_TARGET_ID ? (
              <>
                <div className="config-panel-header">
                  <div>
                    <div style={{ fontSize: 15, fontWeight: 600 }}>加载器界面</div>
                    <p className="config-panel-desc">
                      游戏内 D3D11 叠加配置界面的呼出键、缩放与 UID 隐藏设置（loader_ui.txt）。
                    </p>
                  </div>
                </div>
                <div className="field-list scroller">
                  <div className="field-row">
                    <div className="field-info">
                      <div className="field-label">界面呼出键</div>
                      <div className="field-hint">默认 PAUSE · 右键恢复默认 · Ctrl+Home 永久兜底</div>
                    </div>
                    <div className="field-control">
                      <button
                        type="button"
                        className={`keycap-btn${capturingKey === '__loader_toggle__' ? ' capturing' : ''}`}
                        onClick={() =>
                          setCapturingKey(
                            capturingKey === '__loader_toggle__' ? null : '__loader_toggle__',
                          )
                        }
                        onContextMenu={(e) => {
                          e.preventDefault();
                          void onSaveLoaderConfig(
                            'PAUSE',
                            snapshot.loaderUi.scale,
                            snapshot.loaderUi.hideUid,
                          );
                        }}
                      >
                        {capturingKey === '__loader_toggle__' ? '按键中…' : snapshot.loaderUi.toggle}
                      </button>
                    </div>
                  </div>

                  <div className="field-row">
                    <div className="field-info">
                      <div className="field-label">界面缩放</div>
                      <div className="field-hint">65–100%（默认 85%）</div>
                    </div>
                    <NumericFieldControl
                      field={{
                        key: 'scale',
                        label: '界面缩放',
                        type: 'int',
                        min: 65,
                        max: 100,
                        step: 1,
                        default: 85,
                        unit: '%',
                      }}
                      value={String(snapshot.loaderUi.scale)}
                      onCommit={(nextVal) => {
                        const n = Math.min(100, Math.max(65, Math.round(Number(nextVal) || 85)));
                        void onSaveLoaderConfig(
                          snapshot.loaderUi.toggle,
                          n,
                          snapshot.loaderUi.hideUid,
                        );
                      }}
                    />
                  </div>

                  <div className="field-row">
                    <div className="field-info">
                      <div className="field-label">隐藏游戏 UID</div>
                      <div className="field-hint">清空右下角 HUD 的 UID 文本网格，不改变布局</div>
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
                </div>
              </>
            ) : activeMod ? (
              <>
                <div className="config-panel-header">
                  <div style={{ minWidth: 0 }}>
                    <div style={{ fontSize: 15, fontWeight: 600 }}>{activeMod.uiSchema.title}</div>
                    <p className="config-panel-desc">{activeMod.uiSchema.description}</p>
                  </div>
                  <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
                    {activeMod.uiSchema.fields.length > 8 ? (
                      <div className="search-wrap" style={{ width: 176 }}>
                        <Search />
                        <input
                          type="search"
                          className="input-box"
                          placeholder="筛选参数…"
                          value={fieldQuery}
                          onChange={(e) => setFieldQuery(e.target.value)}
                        />
                      </div>
                    ) : null}
                    <button
                      type="button"
                      className="btn-secondary"
                      onClick={() => void onResetModConfig(activeMod.id)}
                    >
                      <RotateCcw size={13} />
                      <span>恢复默认</span>
                    </button>
                  </div>
                </div>

                <div className="field-list scroller" style={{ flex: 1, minHeight: 0 }}>
                  {filteredFields.map((field) => {
                    const currentValue = activeMod.configValues[field.key] ?? '';
                    const modeKey = `${field.key}_mode`;
                    const isHold =
                      field.holdMode && (activeMod.configValues[modeKey] ?? 'TOGGLE') === 'HOLD';
                    const isCapturing = capturingKey === field.key;
                    const defaultKey =
                      typeof field.default === 'string' ? field.default : String(field.default ?? '');

                    return (
                      <div key={field.key} className="field-row">
                        <div className="field-info">
                          <div className="field-label">{field.label}</div>
                          {field.hint ? <div className="field-hint">{field.hint}</div> : null}
                        </div>

                        {field.type === 'bool' ? (
                          <label className="switch-wrap">
                            <input
                              type="checkbox"
                              role="switch"
                              className="switch-input"
                              checked={isTruthyValue(currentValue)}
                              aria-label={field.label}
                              onChange={(e) =>
                                void onSaveModConfig(activeMod.id, {
                                  [field.key]: e.target.checked ? '1' : '0',
                                })
                              }
                            />
                            <span className="switch-track" />
                          </label>
                        ) : field.type === 'int' || field.type === 'float' ? (
                          <NumericFieldControl
                            field={field}
                            value={currentValue}
                            onCommit={(nextVal) =>
                              void onSaveModConfig(activeMod.id, { [field.key]: nextVal })
                            }
                          />
                        ) : field.type === 'key' ? (
                          <div className="field-control">
                            {field.holdMode ? (
                              <button
                                type="button"
                                className={`mode-pill${isHold ? ' hold' : ''}`}
                                title="切换 Toggle / Hold 模式"
                                onClick={() =>
                                  void onSaveModConfig(activeMod.id, {
                                    [modeKey]: isHold ? 'TOGGLE' : 'HOLD',
                                  })
                                }
                              >
                                {isHold ? 'HOLD' : 'TOGGLE'}
                              </button>
                            ) : null}
                            <button
                              type="button"
                              className={`keycap-btn${isCapturing ? ' capturing' : ''}${isHold ? ' hold' : ''}`}
                              title="左键重绑 · Esc 取消 · 右键恢复默认"
                              onClick={() => setCapturingKey(isCapturing ? null : field.key)}
                              onContextMenu={(e) => {
                                e.preventDefault();
                                const updates: Record<string, string> = { [field.key]: defaultKey };
                                if (field.holdMode) updates[modeKey] = 'TOGGLE';
                                void onSaveModConfig(activeMod.id, updates);
                              }}
                            >
                              {isCapturing ? '按键中…' : currentValue || defaultKey}
                            </button>
                          </div>
                        ) : (
                          <StringFieldControl
                            label={field.label}
                            value={currentValue}
                            onCommit={(nextVal) =>
                              void onSaveModConfig(activeMod.id, { [field.key]: nextVal })
                            }
                          />
                        )}
                      </div>
                    );
                  })}
                  {filteredFields.length === 0 ? (
                    <div className="empty-state">没有匹配的参数项</div>
                  ) : null}
                </div>
              </>
            ) : (
              <div className="empty-state">未检测到带界面配置页的模组</div>
            )}
          </div>
        </div>
      )}
    </section>
  );
}
