import { useState } from 'react';
import {
  CheckCircle2,
  Compass,
  Link2,
  Play,
  Plus,
  QrCode,
  RefreshCw,
  ScanLine,
  ShieldCheck,
  Sparkles,
  Trash2,
  Unlink2,
} from 'lucide-react';
import type { MysAutoLoginEvent, MysWorkspaceState } from '../types';
import { useI18n } from '../i18n';

interface MiyousheViewProps {
  state: MysWorkspaceState | null;
  loading: boolean;
  signInBusy: boolean;
  gameQrBusy: boolean;
  gameBindBusy: boolean;
  gameRunning: boolean;
  serverScheme: string | null;
  autoLoginStatus: MysAutoLoginEvent | null;
  onDismissAutoLoginStatus: () => void;
  onOpenServer: () => void;
  onAddAccount: () => void;
  onRescanAccount: () => void;
  onSwitchAccount: (accountId: string) => void;
  onRemoveAccount: (accountId: string) => void;
  onRefreshActive: () => void;
  onDailySignIn: (accountId: string) => void;
  onScanScreenQr: (accountId: string) => void;
  onConfirmQrUrl: (accountId: string, qrUrl: string) => Promise<boolean>;
  onBindGameLogin: (accountId: string) => void;
  onUnbindGameLogin: (accountId: string) => void;
  onApplyGameLogin: (accountId: string) => void;
  onLaunchWithAccount: (accountId: string) => void;
}

function formatRecoveryTime(secondsRaw: string): string {
  const secs = Number(secondsRaw);
  if (!Number.isFinite(secs) || secs <= 0) return '已回满';
  const hours = Math.floor(secs / 3600);
  const mins = Math.floor((secs % 3600) / 60);
  if (hours > 0) return `约 ${hours} 小时 ${mins} 分后回满`;
  return `约 ${mins} 分钟后回满`;
}

function formatRefreshedAt(ms: number | null): string {
  if (!ms) return '尚未刷新实时数据';
  const d = new Date(ms);
  const hh = String(d.getHours()).padStart(2, '0');
  const mm = String(d.getMinutes()).padStart(2, '0');
  const ss = String(d.getSeconds()).padStart(2, '0');
  return `更新于 ${hh}:${mm}:${ss}`;
}

export function MiyousheView({
  state,
  loading,
  signInBusy,
  gameQrBusy,
  gameBindBusy,
  gameRunning,
  serverScheme,
  autoLoginStatus,
  onDismissAutoLoginStatus,
  onOpenServer,
  onAddAccount,
  onRescanAccount,
  onSwitchAccount,
  onRemoveAccount,
  onRefreshActive,
  onDailySignIn,
  onScanScreenQr,
  onConfirmQrUrl,
  onBindGameLogin,
  onUnbindGameLogin,
  onApplyGameLogin,
  onLaunchWithAccount,
}: MiyousheViewProps) {
  const { t } = useI18n();
  const [confirmRemoveId, setConfirmRemoveId] = useState<string | null>(null);
  const [showManualQr, setShowManualQr] = useState(false);
  const [manualQrUrl, setManualQrUrl] = useState('');

  const accounts = state?.accounts ?? [];
  const active = state?.activeDetail ?? null;

  return (
    <section className="curtain-page" aria-label={t('mys.label')}>
      <div className="page-header">
        <div className="page-title-group">
          <h1 className="page-title">{t('mys.title')}</h1>
          <span className="page-count tabular">{accounts.length}</span>
        </div>
        <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
          {active ? (
            <button
              type="button"
              className="btn-secondary"
              disabled={loading}
              onClick={onRefreshActive}
            >
              <RefreshCw size={13} />
              <span>{loading ? t('common.loading') : t('mys.refreshStatus')}</span>
            </button>
          ) : null}
          <button type="button" className="btn-primary" onClick={onAddAccount}>
            <Plus size={14} />
            <span>{t('mys.addAccount')}</span>
          </button>
        </div>
      </div>

      {serverScheme === 'os' || serverScheme === 'bili' ? (
        <div className="mys-warning-box mys-warning-row" style={{ marginTop: 12 }}>
          <span>
            {t('mys.nonCnNotice', {
              server: serverScheme === 'os' ? t('server.schemeOs') : t('server.schemeBili'),
            })}
          </span>
          <button
            type="button"
            className="btn-secondary mys-mini-btn"
            onClick={onOpenServer}
          >
            {t('mys.goSwitchServer')}
          </button>
        </div>
      ) : null}

      {state?.storeWarning ? (
        <div className="mys-warning-box" style={{ marginTop: 12 }}>
          {state.storeWarning}
        </div>
      ) : null}

      {accounts.length === 0 ? (
        <div className="mys-empty-wrap">
          <div className="card mys-empty-card">
            <Compass size={32} className="mys-empty-icon" />
            <h2>管理你的米游社账号</h2>
            <p>
              支持保存多个米游社账号并在侧栏自由切换：既可用 stoken 替 PC 原神代扫码登录，也可绑定并自动切换游戏本地登录态。
            </p>
            <div className="mys-qr-hint">
              <ShieldCheck size={13} />
              <span>所有凭证与登录态快照均经 Windows DPAPI 加密保存</span>
            </div>
            <button type="button" className="btn-primary" onClick={onAddAccount}>
              <QrCode size={14} />
              <span>扫码添加首个账号</span>
            </button>
          </div>
        </div>
      ) : (
        <div className="mys-page-layout">
          <aside className="card mys-account-rail" aria-label="已保存账号">
            <div className="mys-rail-title">已保存账号</div>
            <div className="mys-account-list scroller">
              {accounts.map((acc) => {
                const confirming = confirmRemoveId === acc.id;
                return (
                  <div
                    key={acc.id}
                    className={`mys-account-item${acc.isActive ? ' active' : ''}`}
                  >
                    <button
                      type="button"
                      className="mys-account-select"
                      aria-current={acc.isActive ? 'true' : undefined}
                      onClick={() => {
                        setConfirmRemoveId(null);
                        if (!acc.isActive) onSwitchAccount(acc.id);
                      }}
                    >
                      <div className="mys-account-name-row">
                        <span className="mys-account-name">{acc.displayLabel}</span>
                        {acc.isActive ? <span className="mys-active-dot" aria-hidden="true" /> : null}
                      </div>
                      <div className="mys-account-sub mono">
                        {acc.roleHint ?? `UID ${acc.uidMasked}`}
                        {acc.hasGameLogin
                          ? acc.gameLoginMatchesCurrent
                            ? ' · 当前游戏'
                            : ' · 已绑游戏'
                          : ''}
                      </div>
                    </button>
                    {confirming ? (
                      <div className="mys-remove-confirm">
                        <button
                          type="button"
                          className="btn-ghost danger mys-mini-btn"
                          onClick={() => {
                            setConfirmRemoveId(null);
                            onRemoveAccount(acc.id);
                          }}
                        >
                          删除
                        </button>
                        <button
                          type="button"
                          className="btn-ghost mys-mini-btn"
                          onClick={() => setConfirmRemoveId(null)}
                        >
                          取消
                        </button>
                      </div>
                    ) : (
                      <button
                        type="button"
                        className="mys-account-remove"
                        title={`移除 ${acc.displayLabel}`}
                        aria-label={`移除 ${acc.displayLabel}`}
                        onClick={() => setConfirmRemoveId(acc.id)}
                      >
                        <Trash2 size={13} />
                      </button>
                    )}
                  </div>
                );
              })}
            </div>
            <button type="button" className="btn-secondary mys-rail-add" onClick={onAddAccount}>
              <Plus size={13} />
              <span>添加账号</span>
            </button>
          </aside>

          <div className="mys-detail-col scroller">
            {active ? (
              <>
                <div className="card mys-detail-header">
                  <div className="mys-detail-identity">
                    <div className="mys-profile-name-lg">
                      {active.accountName || `米游社账号 ${active.uidMasked}`}
                    </div>
                    <div className="mys-detail-tags">
                      <span className="tag mono">UID {active.uidMasked}</span>
                      <span className="tag">DPAPI 加密</span>
                      {active.hasWebTokens ? <span className="tag ok">含 Web Token</span> : null}
                      <span className="tag">{formatRefreshedAt(active.refreshedAtMs)}</span>
                    </div>
                  </div>
                  <div className="mys-detail-actions">
                    <div
                      className={`mys-sign-pill${active.isSignedToday ? ' signed' : ''}`}
                    >
                      <CheckCircle2 size={13} />
                      <span>
                        {active.isSignedToday === true
                          ? t('mys.signed')
                          : active.isSignedToday === false
                            ? t('mys.unsigned')
                            : t('common.refresh')}
                      </span>
                    </div>
                    <button
                      type="button"
                      className="btn-secondary"
                      onClick={onRescanAccount}
                    >
                      <QrCode size={13} />
                      <span>重新扫码</span>
                    </button>
                    <button
                      type="button"
                      className="btn-primary"
                      disabled={signInBusy || active.isSignedToday === true}
                      onClick={() => onDailySignIn(active.id)}
                    >
                      <Sparkles size={13} />
                      <span>
                        {active.isSignedToday === true
                          ? t('mys.signed')
                          : signInBusy
                            ? t('common.loading')
                            : t('mys.dailySign')}
                      </span>
                    </button>
                  </div>
                </div>

                {active.warning ? (
                  <div className="mys-warning-box mys-warning-row">
                    <span>{active.warning}</span>
                    {active.warning.includes('登录态已失效') ? (
                      <button
                        type="button"
                        className="btn-secondary mys-mini-btn"
                        onClick={onRescanAccount}
                      >
                        重新扫码
                      </button>
                    ) : null}
                  </div>
                ) : null}

                {/* Game Login Card: Route 1 (QR Auto-Confirm) + Route 2 (Registry Snapshot) */}
                <div className="card mys-section-card">
                  <div className="mys-section-head">
                    <div className="mys-section-title" style={{ marginBottom: 0 }}>
                      游戏登录（PC 原神）
                    </div>
                    <span
                      className={`tag ${
                        active.gameLoginMatchesCurrent
                          ? 'ok'
                          : active.hasGameLogin
                            ? ''
                            : 'warn'
                      }`}
                    >
                      {active.gameLoginMatchesCurrent
                        ? '已与当前游戏一致'
                        : active.hasGameLogin
                          ? '已绑定快照 · 启动自动切号'
                          : '未绑定游戏快照'}
                    </span>
                  </div>

                  <div className="mys-game-login-actions">
                    <button
                      type="button"
                      className="btn-primary"
                      disabled={gameQrBusy}
                      onClick={() => onScanScreenQr(active.id)}
                    >
                      <ScanLine size={13} />
                      <span>
                        {gameQrBusy ? t('common.loading') : t('mys.scanGameQr')}
                      </span>
                    </button>
                    <button
                      type="button"
                      className="btn-secondary"
                      onClick={() => setShowManualQr((v) => !v)}
                    >
                      <QrCode size={13} />
                      <span>{showManualQr ? t('common.close') : t('mys.pasteGameQr')}</span>
                    </button>
                  </div>

                  {autoLoginStatus && autoLoginStatus.accountId === active.id ? (
                    <div
                      className="mys-warning-box mys-warning-row"
                      style={{
                        marginTop: 10,
                        ...(autoLoginStatus.phase === 'qr_confirmed' ||
                        autoLoginStatus.phase === 'bound'
                          ? {
                              background: 'rgba(16, 185, 129, 0.12)',
                              borderColor: 'rgba(16, 185, 129, 0.35)',
                              color: '#6ee7b7',
                            }
                          : autoLoginStatus.phase === 'watching'
                            ? {
                                background: 'rgba(20, 184, 166, 0.10)',
                                borderColor: 'rgba(20, 184, 166, 0.30)',
                                color: '#99f6e4',
                              }
                            : {}),
                      }}
                    >
                      <span>{autoLoginStatus.message}</span>
                      <button
                        type="button"
                        className="btn-ghost mys-mini-btn"
                        onClick={onDismissAutoLoginStatus}
                      >
                        关闭
                      </button>
                    </div>
                  ) : null}

                  {showManualQr ? (
                    <form
                      className="mys-manual-qr-row"
                      onSubmit={(e) => {
                        e.preventDefault();
                        const trimmed = manualQrUrl.trim();
                        if (!trimmed || gameQrBusy) return;
                        void onConfirmQrUrl(active.id, trimmed).then((ok) => {
                          if (ok) {
                            setManualQrUrl('');
                            setShowManualQr(false);
                          }
                        });
                      }}
                    >
                      <input
                        type="url"
                        className="input-box"
                        placeholder="粘贴 https://user.mihoyo.com/... 二维码链接"
                        value={manualQrUrl}
                        onChange={(e) => setManualQrUrl(e.target.value)}
                      />
                      <button
                        type="submit"
                        className="btn-primary"
                        disabled={gameQrBusy || !manualQrUrl.trim()}
                      >
                        确认登录
                      </button>
                    </form>
                  ) : null}

                  <div className="mys-snapshot-divider" />

                  <div className="mys-snapshot-row">
                    <div className="mys-snapshot-hint">
                      {state?.currentGameLoginPresent
                        ? '已检测到有效游戏登录态（MIHOYOSDK_ADL_*）。点「绑定当前登录态」保存快照后，下次启动自动切号直登。'
                        : '当前游戏处于未登录或已登出状态（仅占位键值）。点击下方「以此号启动（首次自动扫码）」，进游戏切到二维码页即可自动登录并绑定。'}
                    </div>
                    <div className="mys-snapshot-btns">
                      <button
                        type="button"
                        className="btn-secondary"
                        disabled={gameBindBusy || !state?.currentGameLoginPresent}
                        onClick={() => onBindGameLogin(active.id)}
                      >
                        <Link2 size={13} />
                        <span>{active.hasGameLogin ? '更新登录态快照' : '绑定当前登录态'}</span>
                      </button>
                      {active.hasGameLogin ? (
                        <>
                          <button
                            type="button"
                            className="btn-secondary"
                            disabled={gameBindBusy || gameRunning || active.gameLoginMatchesCurrent}
                            title={gameRunning ? '请先关闭游戏再切换' : '立即写入注册表'}
                            onClick={() => onApplyGameLogin(active.id)}
                          >
                            切到此号
                          </button>
                          <button
                            type="button"
                            className="btn-ghost danger"
                            disabled={gameBindBusy}
                            onClick={() => onUnbindGameLogin(active.id)}
                          >
                            <Unlink2 size={13} />
                            <span>解绑</span>
                          </button>
                        </>
                      ) : null}
                      <button
                        type="button"
                        className="btn-primary"
                        disabled={gameRunning}
                        onClick={() => onLaunchWithAccount(active.id)}
                      >
                        <Play size={13} />
                        <span>{t('mys.launchWithAccount')}</span>
                      </button>
                    </div>
                  </div>
                </div>

                {active.roles.length > 0 ? (
                  <div className="card mys-section-card">
                    <div className="mys-section-title">绑定原神角色</div>
                    <div className="mys-role-list">
                      {active.roles.map((role) => (
                        <div
                          className="mys-role-row"
                          key={`${role.region}-${role.gameUidMasked}`}
                        >
                          <span>
                            {role.regionName} ({role.region})
                            {role.nickname ? ` · ${role.nickname}` : ''}
                          </span>
                          <span className="mono">
                            Lv.{role.level} · {role.gameUidMasked}
                          </span>
                        </div>
                      ))}
                    </div>
                  </div>
                ) : null}

                {active.widget ? (
                  <div className="card mys-section-card">
                    <div className="mys-section-title">实时便笺</div>
                    <div className="mys-stat-grid">
                      <div className="mys-stat-card">
                        <div className="mys-stat-label">原粹树脂</div>
                        <div className="mys-stat-value mono">
                          {active.widget.currentResin} / {active.widget.maxResin}
                        </div>
                        <div className="mys-stat-sub">
                          {formatRecoveryTime(active.widget.resinRecoveryTime)}
                        </div>
                      </div>
                      <div className="mys-stat-card">
                        <div className="mys-stat-label">每日委托</div>
                        <div className="mys-stat-value mono">
                          {active.widget.finishedTaskNum} / {active.widget.totalTaskNum}
                        </div>
                        <div className="mys-stat-sub">
                          {active.widget.isExtraTaskRewardReceived
                            ? '额外奖励已领取'
                            : '额外奖励未领取'}
                        </div>
                      </div>
                      <div className="mys-stat-card">
                        <div className="mys-stat-label">探索派遣</div>
                        <div className="mys-stat-value mono">
                          {active.widget.currentExpeditionNum} / {active.widget.maxExpeditionNum}
                        </div>
                        <div className="mys-stat-sub">当前派遣槽位</div>
                      </div>
                      <div className="mys-stat-card">
                        <div className="mys-stat-label">洞天宝钱</div>
                        <div className="mys-stat-value mono">
                          {active.widget.currentHomeCoin} / {active.widget.maxHomeCoin}
                        </div>
                        <div className="mys-stat-sub">尘歌壶实时储量</div>
                      </div>
                    </div>
                  </div>
                ) : (
                  <div className="card mys-section-card">
                    <div className="mys-section-title">实时便笺</div>
                    <div className="empty-state" style={{ padding: '18px 12px' }}>
                      {loading ? '正在拉取实时便笺…' : '点击右上角「刷新当前」加载实时树脂与委托数据'}
                    </div>
                  </div>
                )}
              </>
            ) : null}
          </div>
        </div>
      )}
    </section>
  );
}
