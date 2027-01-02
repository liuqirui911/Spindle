import { useCallback, useEffect, useMemo, useRef, useState, type KeyboardEvent } from 'react';
import {
  Download,
  FolderOpen,
  Link2,
  RefreshCw,
  Search,
  Sparkles,
  Trash2,
  Upload,
  X,
} from 'lucide-react';
import { gachaQueryRecords } from '../api';
import { useI18n } from '../i18n';
import type {
  GachaPoolStats,
  GachaRecordsPage,
  GachaSyncProgressEvent,
  GachaWorkspaceState,
} from '../types';

interface GachaViewProps {
  state: GachaWorkspaceState | null;
  hasMysAccount: boolean;
  syncing: boolean;
  syncProgress: GachaSyncProgressEvent | null;
  onSync: (source: 'miyoushe' | 'cache' | 'url', rawUrl?: string, fullRefresh?: boolean) => void;
  onCancelSync: () => void;
  onSwitchProfile: (uid: string) => void;
  onDeleteProfile: (uid: string) => void;
  onImportUigf: () => void;
  onExportUigf: () => void;
}

const TABS: { id: string; label: string }[] = [
  { id: '301', label: '角色活动' },
  { id: '302', label: '武器活动' },
  { id: '200', label: '常驻祈愿' },
  { id: '500', label: '集录祈愿' },
  { id: '100', label: '新手祈愿' },
  { id: 'all', label: '全部明细' },
];

const POOL_NAME_MAP: Record<string, string> = {
  '301': '角色活动祈愿',
  '400': '角色活动祈愿-2',
  '302': '武器活动祈愿',
  '200': '常驻祈愿',
  '500': '集录祈愿',
  '100': '新手祈愿',
};

const PAGE_SIZE = 50;

function formatTagLabel(tag: string | null | undefined): string {
  if (tag === 'up') return '不歪';
  if (tag === 'lost') return '歪';
  if (tag === 'guaranteed') return '大保底';
  return '';
}

function pityTone(pity: number, soft: number, hard: number): string {
  if (pity >= soft) return 'high';
  if (pity >= Math.floor(hard * 0.55)) return 'mid';
  return 'low';
}

function formatUpdatedAt(ms: number): string {
  if (!ms) return '';
  const d = new Date(ms);
  const mm = String(d.getMonth() + 1).padStart(2, '0');
  const dd = String(d.getDate()).padStart(2, '0');
  const hh = String(d.getHours()).padStart(2, '0');
  const mi = String(d.getMinutes()).padStart(2, '0');
  return `${mm}-${dd} ${hh}:${mi}`;
}

export function GachaView({
  state,
  hasMysAccount,
  syncing,
  syncProgress,
  onSync,
  onCancelSync,
  onSwitchProfile,
  onDeleteProfile,
  onImportUigf,
  onExportUigf,
}: GachaViewProps) {
  const { t } = useI18n();
  const [activeTab, setActiveTab] = useState<string>('301');
  const [rankFilter, setRankFilter] = useState<string>('all');
  const [searchInput, setSearchInput] = useState<string>('');
  const [searchQuery, setSearchQuery] = useState<string>('');
  const [page, setPage] = useState<number>(1);
  const [records, setRecords] = useState<GachaRecordsPage | null>(null);
  const [recordsLoading, setRecordsLoading] = useState<boolean>(false);

  const [showMoreSources, setShowMoreSources] = useState<boolean>(false);
  const [manualUrl, setManualUrl] = useState<string>('');
  const [fullRefresh, setFullRefresh] = useState<boolean>(false);
  const [confirmDelete, setConfirmDelete] = useState<boolean>(false);

  const tabRefs = useRef<Map<string, HTMLButtonElement | null>>(new Map());

  const activeUid = state?.activeUid ?? null;
  const profiles = state?.profiles ?? [];
  const pools = state?.pools ?? [];

  const pool301 = useMemo(
    () => pools.find((p) => p.poolType === '301') ?? null,
    [pools],
  );
  const pool302 = useMemo(
    () => pools.find((p) => p.poolType === '302') ?? null,
    [pools],
  );
  const selectedPool: GachaPoolStats | null = useMemo(
    () => (activeTab === 'all' ? null : pools.find((p) => p.poolType === activeTab) ?? null),
    [pools, activeTab],
  );

  // Debounce search text
  useEffect(() => {
    const timer = window.setTimeout(() => {
      setSearchQuery(searchInput.trim());
      setPage(1);
    }, 180);
    return () => window.clearTimeout(timer);
  }, [searchInput]);

  // Reset pagination & delete confirmation on profile or tab changes
  useEffect(() => {
    setPage(1);
    setConfirmDelete(false);
  }, [activeUid]);

  const loadRecords = useCallback(async () => {
    if (!activeUid) {
      setRecords(null);
      return;
    }
    setRecordsLoading(true);
    try {
      const res = await gachaQueryRecords({
        uid: activeUid,
        poolType: activeTab,
        rankType: rankFilter,
        search: searchQuery || null,
        page,
        pageSize: PAGE_SIZE,
      });
      setRecords(res);
    } finally {
      setRecordsLoading(false);
    }
  }, [activeUid, activeTab, rankFilter, searchQuery, page]);

  useEffect(() => {
    void loadRecords();
  }, [loadRecords, state?.overall.totalPulls]);

  const selectTab = useCallback((tabId: string, focusButton = false) => {
    setActiveTab(tabId);
    setPage(1);
    const btn = tabRefs.current.get(tabId);
    if (btn) {
      btn.scrollIntoView({ block: 'nearest', inline: 'nearest' });
      if (focusButton) btn.focus();
    }
  }, []);

  const handleTabKeyDown = useCallback(
    (e: KeyboardEvent<HTMLDivElement>) => {
      const idx = TABS.findIndex((t) => t.id === activeTab);
      if (idx < 0) return;
      let nextIdx: number | null = null;
      if (e.key === 'ArrowRight') nextIdx = (idx + 1) % TABS.length;
      else if (e.key === 'ArrowLeft') nextIdx = (idx - 1 + TABS.length) % TABS.length;
      else if (e.key === 'Home') nextIdx = 0;
      else if (e.key === 'End') nextIdx = TABS.length - 1;
      if (nextIdx !== null) {
        e.preventDefault();
        selectTab(TABS[nextIdx].id, true);
      }
    },
    [activeTab, selectTab],
  );

  const totalPages = records ? Math.max(1, Math.ceil(records.total / records.pageSize)) : 1;

  return (
    <section className="curtain-page" aria-label={t('gacha.label')}>
      <div className="page-header gacha-header">
        <div className="page-title-group">
          <h1 className="page-title">{t('gacha.title')}</h1>
          {profiles.length > 0 ? (
            <select
              className="gacha-uid-select mono"
              aria-label="切换存档 UID"
              value={activeUid ?? ''}
              onChange={(e) => onSwitchProfile(e.target.value)}
            >
              {profiles.map((p) => (
                <option key={p.uid} value={p.uid}>
                  UID {p.uid}
                  {p.nickname ? ` · ${p.nickname}` : ''} ({p.totalPulls} 抽)
                </option>
              ))}
            </select>
          ) : (
            <span className="page-count">未导入记录</span>
          )}
        </div>
        <div className="gacha-header-actions">
          <button
            type="button"
            className="btn-primary"
            disabled={syncing || !hasMysAccount}
            title={hasMysAccount ? '通过已登录米游社账号获取 authkey 并同步' : '请先在「米游社」页面添加账号'}
            onClick={() => onSync('miyoushe', undefined, fullRefresh)}
          >
            <RefreshCw size={13} />
            <span>{t('gacha.sync')}</span>
          </button>
          <button
            type="button"
            className="btn-secondary"
            disabled={syncing}
            title={state?.cachePathHint ?? '请先在游戏内打开祈愿历史记录'}
            onClick={() => onSync('cache', undefined, fullRefresh)}
          >
            <FolderOpen size={13} />
            <span>从缓存同步</span>
          </button>
          <button
            type="button"
            className="btn-secondary"
            aria-expanded={showMoreSources}
            onClick={() => setShowMoreSources((v) => !v)}
          >
            <Link2 size={13} />
            <span>{showMoreSources ? '收起工具' : '更多 / 导入导出'}</span>
          </button>
        </div>
      </div>

      {state?.storageWarning ? (
        <div className="mys-warning-box" style={{ marginTop: 10 }}>
          {state.storageWarning}
        </div>
      ) : null}

      {showMoreSources ? (
        <div className="card gacha-tools-drawer">
          <form
            className="gacha-url-row"
            onSubmit={(e) => {
              e.preventDefault();
              const trimmed = manualUrl.trim();
              if (!trimmed || syncing) return;
              onSync('url', trimmed, fullRefresh);
            }}
          >
            <input
              type="url"
              className="input-box"
              placeholder="粘贴抽卡记录链接（webstatic.mihoyo.com 或 getGachaLog，含 authkey）"
              value={manualUrl}
              onChange={(e) => setManualUrl(e.target.value)}
            />
            <button type="submit" className="btn-primary" disabled={syncing || !manualUrl.trim()}>
              链接同步
            </button>
          </form>

          <div className="gacha-tools-bottom">
            <label className="gacha-full-toggle">
              <input
                type="checkbox"
                checked={fullRefresh}
                onChange={(e) => setFullRefresh(e.target.checked)}
              />
              <span>全量刷新（忽略本地断点，完整重拉官方近 1 年记录）</span>
            </label>

            <div className="gacha-io-btns">
              <button type="button" className="btn-secondary" disabled={syncing} onClick={onImportUigf}>
                <Upload size={13} />
                <span>{t('gacha.import')}</span>
              </button>
              <button
                type="button"
                className="btn-secondary"
                disabled={syncing || !activeUid}
                onClick={onExportUigf}
              >
                <Download size={13} />
                <span>{t('gacha.export')}</span>
              </button>
              {activeUid ? (
                confirmDelete ? (
                  <div className="mys-remove-confirm">
                    <button
                      type="button"
                      className="btn-ghost danger mys-mini-btn"
                      onClick={() => {
                        setConfirmDelete(false);
                        onDeleteProfile(activeUid);
                      }}
                    >
                      确认删除 UID {activeUid}
                    </button>
                    <button
                      type="button"
                      className="btn-ghost mys-mini-btn"
                      onClick={() => setConfirmDelete(false)}
                    >
                      取消
                    </button>
                  </div>
                ) : (
                  <button
                    type="button"
                    className="btn-ghost danger"
                    onClick={() => setConfirmDelete(true)}
                  >
                    <Trash2 size={13} />
                    <span>删除档案</span>
                  </button>
                )
              ) : null}
            </div>
          </div>
        </div>
      ) : null}

      {syncing || (syncProgress && syncProgress.active) ? (
        <div className="card gacha-sync-banner" role="status" aria-live="polite">
          <div className="gacha-sync-info">
            <div className="gacha-sync-title">
              {syncProgress?.message || '正在同步祈愿记录…'}
            </div>
            <div className="gacha-sync-bar" aria-hidden="true">
              <div className="gacha-sync-bar-indeterminate" />
            </div>
          </div>
          <button type="button" className="btn-ghost" onClick={onCancelSync}>
            <X size={13} />
            <span>取消</span>
          </button>
        </div>
      ) : null}

      {!activeUid || (state?.overall.totalPulls ?? 0) === 0 ? (
        <div className="mys-empty-wrap">
          <div className="card mys-empty-card gacha-empty-card">
            <Sparkles size={32} className="mys-empty-icon" />
            <h2>{t('gacha.title')}</h2>
            <p>{t('gacha.noData')}</p>
            <div className="gacha-empty-actions">
              <button
                type="button"
                className="btn-primary"
                disabled={syncing || !hasMysAccount}
                onClick={() => onSync('miyoushe', undefined, false)}
              >
                <RefreshCw size={14} />
                <span>米游社直连获取</span>
              </button>
              <button
                type="button"
                className="btn-secondary"
                disabled={syncing}
                onClick={() => onSync('cache', undefined, false)}
              >
                <FolderOpen size={14} />
                <span>读取原神缓存</span>
              </button>
              <button
                type="button"
                className="btn-secondary"
                onClick={() => setShowMoreSources(true)}
              >
                <Link2 size={14} />
                <span>粘贴链接</span>
              </button>
              <button type="button" className="btn-secondary" onClick={onImportUigf}>
                <Upload size={14} />
                <span>导入 UIGF JSON</span>
              </button>
            </div>
          </div>
        </div>
      ) : (
        <div className="gacha-body scroller">
          {/* 4-card KPI strip */}
          <div className="gacha-kpi-grid">
            <div className="card gacha-kpi-card">
              <div className="mys-stat-label">{t('gacha.totalPulls')} · {t('gacha.primogems')}</div>
              <div className="mys-stat-value tabular">
                {state?.overall.totalPulls.toLocaleString()} 抽
              </div>
              <div className="mys-stat-sub tabular">
                {(state?.overall.totalPrimogems ?? 0).toLocaleString()} 原石 · 5★ {state?.overall.totalFiveStars ?? 0}
              </div>
            </div>

            <div className="card gacha-kpi-card">
              <div className="mys-stat-label">角色活动池保底</div>
              <div className="mys-stat-value tabular">
                {pool301?.currentPity5 ?? 0} / {pool301?.hardPity ?? 90}
              </div>
              <div className="mys-stat-sub tabular">
                4★ 垫抽 {pool301?.currentPity4 ?? 0} / 10
                {pool301?.avgPity5 != null ? ` · 均金 ${pool301.avgPity5.toFixed(1)}` : ''}
              </div>
            </div>

            <div className="card gacha-kpi-card">
              <div className="mys-stat-label">武器活动池保底</div>
              <div className="mys-stat-value tabular">
                {pool302?.currentPity5 ?? 0} / {pool302?.hardPity ?? 80}
              </div>
              <div className="mys-stat-sub tabular">
                4★ 垫抽 {pool302?.currentPity4 ?? 0} / 10
                {pool302?.avgPity5 != null ? ` · 均金 ${pool302.avgPity5.toFixed(1)}` : ''}
              </div>
            </div>

            <div className="card gacha-kpi-card">
              <div className="mys-stat-label">小保底不歪率 · 出金率</div>
              <div className="mys-stat-value tabular">
                {pool301?.win5050Rate != null ? `${pool301.win5050Rate.toFixed(1)}%` : '—'}
              </div>
              <div className="mys-stat-sub tabular">
                {pool301 && pool301.win5050Count + pool301.lose5050Count > 0
                  ? `${pool301.win5050Count} 赢 / ${pool301.lose5050Count} 歪`
                  : '暂无可统计小保底'}
                {pool301 && pool301.avgUpPity5 != null
                  ? ` · 均 UP ${pool301.avgUpPity5.toFixed(1)}`
                  : ''}
              </div>
            </div>
          </div>

          {/* Single-row scrollable accessible tablist (Modern Web Guidance `tabs`) */}
          <div className="gacha-tabs-shell">
            <div
              role="tablist"
              aria-label="祈愿卡池切换"
              className="gacha-tablist"
              onKeyDown={handleTabKeyDown}
            >
              {TABS.map((tab) => {
                const selected = activeTab === tab.id;
                const count =
                  tab.id === 'all'
                    ? state?.overall.totalPulls ?? 0
                    : pools.find((p) => p.poolType === tab.id)?.total ?? 0;
                return (
                  <button
                    key={tab.id}
                    ref={(el) => {
                      tabRefs.current.set(tab.id, el);
                    }}
                    type="button"
                    role="tab"
                    id={`gacha-tab-${tab.id}`}
                    aria-selected={selected}
                    tabIndex={selected ? 0 : -1}
                    className="gacha-tab"
                    onClick={() => selectTab(tab.id)}
                  >
                    <span>{tab.label}</span>
                    <span className="gacha-tab-count tabular">{count}</span>
                  </button>
                );
              })}
            </div>
            {activeUid ? (
              <span className="gacha-updated-hint mono">
                {state?.overall.firstTime && state?.overall.lastTime
                  ? `${state.overall.firstTime.slice(0, 10)} ~ ${state.overall.lastTime.slice(0, 10)} · `
                  : ''}
                更新 {formatUpdatedAt(profiles.find((p) => p.uid === activeUid)?.updatedAtMs ?? 0)}
              </span>
            ) : null}
          </div>

          {/* Active tabpanel */}
          <div
            role="tabpanel"
            aria-labelledby={`gacha-tab-${activeTab}`}
            className="gacha-tabpanel"
          >
            {selectedPool ? (
              <div className="card gacha-pool-card">
                <div className="gacha-pool-top">
                  <div>
                    <div className="mys-section-title" style={{ marginBottom: 4 }}>
                      {selectedPool.poolName}
                    </div>
                    <div className="gacha-pool-meta tabular">
                      共 {selectedPool.total} 抽 · 5★ {selectedPool.count5} ({selectedPool.rate5.toFixed(2)}%) · 4★ {selectedPool.count4} ({selectedPool.rate4.toFixed(2)}%)
                      {selectedPool.avgPity5 != null
                        ? ` · 平均出金 ${selectedPool.avgPity5.toFixed(1)} 抽`
                        : ''}
                    </div>
                  </div>
                  <div className="gacha-pity-badge tabular">
                    已垫 <strong>{selectedPool.currentPity5}</strong> / {selectedPool.hardPity}
                  </div>
                </div>

                <div className="gacha-pity-track" aria-label={`当前五星垫抽 ${selectedPool.currentPity5} / ${selectedPool.hardPity}`}>
                  <div
                    className={`gacha-pity-fill ${pityTone(selectedPool.currentPity5, selectedPool.softPity, selectedPool.hardPity)}`}
                    style={{
                      width: `${Math.min(100, (selectedPool.currentPity5 / Math.max(1, selectedPool.hardPity)) * 100)}%`,
                    }}
                  />
                </div>

                {selectedPool.fiveStars.length > 0 ? (
                  <div className="gacha-five-star-list">
                    {selectedPool.fiveStars.map((fs) => {
                      const tagLabel = formatTagLabel(fs.tag);
                      return (
                        <div
                          key={fs.id}
                          className={`gacha-five-chip ${pityTone(fs.pity, selectedPool.softPity, selectedPool.hardPity)}`}
                          title={`${fs.time} · 第 ${fs.pity} 抽`}
                        >
                          <span className="gacha-five-name">{fs.name}</span>
                          <span className="gacha-five-pity tabular">{fs.pity}</span>
                          {tagLabel ? (
                            <span className={`gacha-five-tag tag-${fs.tag}`}>{tagLabel}</span>
                          ) : null}
                        </div>
                      );
                    })}
                  </div>
                ) : (
                  <div className="gacha-pool-empty">该卡池暂无五星记录</div>
                )}
              </div>
            ) : null}

            {/* Responsive records table (Modern Web Guidance `responsive-table`) */}
            <div className="card gacha-table-card">
              <div className="gacha-filter-bar">
                <div className="gacha-rank-group" role="group" aria-label="按星级筛选">
                  {[
                    { id: 'all', label: '全部' },
                    { id: '5', label: '5★' },
                    { id: '4', label: '4★' },
                    { id: '3', label: '3★' },
                  ].map((rk) => (
                    <button
                      key={rk.id}
                      type="button"
                      className={`gacha-rank-chip${rankFilter === rk.id ? ' active' : ''}`}
                      aria-pressed={rankFilter === rk.id}
                      onClick={() => {
                        setRankFilter(rk.id);
                        setPage(1);
                      }}
                    >
                      {rk.label}
                    </button>
                  ))}
                </div>

                <label className="gacha-search-wrap">
                  <Search size={13} aria-hidden="true" />
                  <input
                    type="search"
                    className="gacha-search-input"
                    placeholder="搜索角色或武器名称…"
                    value={searchInput}
                    onChange={(e) => setSearchInput(e.target.value)}
                  />
                </label>

                <span className="gacha-match-count tabular">
                  {recordsLoading ? '查询中…' : `共 ${records?.total ?? 0} 条`}
                </span>
              </div>

              <div
                tabIndex={0}
                role="region"
                aria-labelledby="gacha-records-caption"
                className="gacha-table-wrapper scroller"
              >
                <table className="gacha-table">
                  <caption id="gacha-records-caption" className="sr-only">
                    原神祈愿记录明细
                  </caption>
                  <thead>
                    <tr>
                      <th scope="col">名称</th>
                      <th scope="col">时间</th>
                      <th scope="col">类型</th>
                      <th scope="col">星级</th>
                      <th scope="col">卡池</th>
                      <th scope="col">抽数</th>
                    </tr>
                  </thead>
                  <tbody>
                    {records && records.items.length > 0 ? (
                      records.items.map((row) => {
                        const tagLabel = formatTagLabel(row.tag);
                        return (
                          <tr key={row.id} className={`rank-${row.rankType}`}>
                            <th scope="row" className="gacha-cell-name">
                              <span>{row.name}</span>
                              {tagLabel ? (
                                <span className={`gacha-five-tag tag-${row.tag}`}>{tagLabel}</span>
                              ) : null}
                            </th>
                            <td className="mono">{row.time}</td>
                            <td>{row.itemType}</td>
                            <td>
                              <span className={`gacha-rank-pill rank-${row.rankType}`}>
                                {row.rankType}★
                              </span>
                            </td>
                            <td>{POOL_NAME_MAP[row.gachaType] ?? row.gachaType}</td>
                            <td className="tabular">{row.pity != null ? row.pity : '—'}</td>
                          </tr>
                        );
                      })
                    ) : (
                      <tr>
                        <td colSpan={6} className="gacha-table-empty">
                          {recordsLoading ? '正在加载记录…' : '当前筛选条件下没有记录'}
                        </td>
                      </tr>
                    )}
                  </tbody>
                </table>
              </div>

              {records && records.total > records.pageSize ? (
                <div className="gacha-pagination">
                  <button
                    type="button"
                    className="btn-secondary mys-mini-btn"
                    disabled={page <= 1}
                    onClick={() => setPage((p) => Math.max(1, p - 1))}
                  >
                    上一页
                  </button>
                  <span className="tabular gacha-page-info">
                    第 {page} / {totalPages} 页
                  </span>
                  <button
                    type="button"
                    className="btn-secondary mys-mini-btn"
                    disabled={page >= totalPages}
                    onClick={() => setPage((p) => Math.min(totalPages, p + 1))}
                  >
                    下一页
                  </button>
                </div>
              ) : null}
            </div>
          </div>
        </div>
      )}
    </section>
  );
}
